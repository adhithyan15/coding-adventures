//! VOS-008 slice 4: the card pump moves columns and bytes both ways.
//!
//! Every claim is executed: an empty card pair pumps nothing; feeding
//! fills the reader with validated columns in order and draining
//! empties the punch in byte order; a full window keeps untaken bytes
//! in the source; a sealed deck latches end-of-data; a wide column
//! latches bad-column and drops only that pair; an incomplete trailing
//! pair latches bad-column; an empty punch drains nothing.

use emu_core::{Device, UnitReq};
use emu_dev_card::{
    CardPunch, CardPunchState, CardReader, CardReaderState, CARD_BAD_COLUMN, CARD_END_OF_DATA,
    CARD_WINDOW_BYTES,
};
use emu_host_card::{card_pump, CardPair, CardPumpReport};
use emu_host_console::{CaptureSink, ScriptSource, SCRIPT_BYTES};

fn scripted(pairs: &[u8]) -> ScriptSource {
    let mut buf = [0u8; SCRIPT_BYTES];
    // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
    #[allow(clippy::needless_range_loop)]
    for i in 0..SCRIPT_BYTES {
        if i < pairs.len() {
            buf[i] = pairs[i];
        }
    }
    let (src, dropped) = ScriptSource::new().script(buf, pairs.len() as u16);
    assert_eq!(dropped, 0);
    src
}

fn fresh_pair() -> CardPair {
    CardPair::new(CardReader::init(), CardPunch::init())
}

fn punch_store(state: CardPunchState, byte: u8) -> CardPunchState {
    let (reply, next) = CardPunch::access(state, UnitReq::new(0, Some(byte)), 0);
    assert!(reply.refused().is_none());
    next
}

fn reader_column(state: CardReaderState) -> (u16, CardReaderState) {
    let (reply, next) = CardReader::access(state, UnitReq::new(0, None), 0);
    assert!(reply.refused().is_none());
    let low = reply.data();
    let (reply, next) = CardReader::access(next, UnitReq::new(0, None), 0);
    assert!(reply.refused().is_none());
    ((low as u16) | ((reply.data() as u16) << 8), next)
}

#[test]
fn empty_pair_pumps_nothing() {
    let (pair, _, snk, report) = card_pump(fresh_pair(), ScriptSource::new(), CaptureSink::new());
    assert_eq!(report, CardPumpReport::new(0, 0, None));
    assert_eq!(report.fed(), 0);
    assert_eq!(report.drained(), 0);
    assert_eq!(report.feed_refused(), None);
    assert_eq!(CardReader::columns_waiting(pair.reader()), 0);
    assert_eq!(CardPunch::window_len(pair.punch()), 0);
    let (_, len) = snk.captured();
    assert_eq!(len, 0);
}

#[test]
fn feed_then_drain_round_trip() {
    let mut pair = fresh_pair();
    pair = CardPair::new(pair.reader(), punch_store(pair.punch(), 0xBC));
    pair = CardPair::new(pair.reader(), punch_store(pair.punch(), 0x0A));
    // Two low-first pairs: 0x0234 and 0x0FFF (the column maximum).
    let (pair, _, snk, report) = card_pump(
        pair,
        scripted(&[0x34, 0x02, 0xFF, 0x0F]),
        CaptureSink::new(),
    );
    assert_eq!(report, CardPumpReport::new(2, 2, None));
    let (bytes, len) = snk.captured();
    assert_eq!(len, 2);
    assert_eq!(&bytes[0..2], &[0xBC, 0x0A]);
    // The fed columns sit in the reader window, oldest first.
    let (mut reader, punch) = (pair.reader(), pair.punch());
    assert_eq!(CardPunch::window_len(punch), 0);
    for want in [0x0234u16, 0x0FFFu16] {
        let (got, next) = reader_column(reader);
        assert_eq!(got, want);
        reader = next;
    }
    assert_eq!(CardReader::columns_waiting(reader), 0);
}

#[test]
fn full_window_keeps_untaken_bytes_in_source() {
    // Prefill the reader to its 320-byte window through the bus side,
    // then pump a fresh pair of columns: the room check breaks before
    // taking anything.
    let mut reader = CardReader::init();
    for _ in 0..CARD_WINDOW_BYTES / 2 {
        let (next, refused) = CardReader::feed(reader, 0x555);
        assert_eq!(refused, None);
        reader = next;
    }
    let pair = CardPair::new(reader, CardPunch::init());
    let (pair, src, _, report) = card_pump(pair, scripted(&[0x01, 0x02]), CaptureSink::new());
    assert_eq!(report, CardPumpReport::new(0, 0, None));
    assert_eq!(CardReader::columns_waiting(pair.reader()), 160);
    // The untaken pair is still in the source: a fresh reader takes it
    // on the next pump.
    let (pair2, _, _, report2) = card_pump(
        CardPair::new(CardReader::init(), pair.punch()),
        src,
        CaptureSink::new(),
    );
    assert_eq!(report2, CardPumpReport::new(1, 0, None));
    assert_eq!(CardReader::columns_waiting(pair2.reader()), 1);
}

#[test]
fn sealed_deck_latches_end_of_data() {
    let pair = CardPair::new(CardReader::seal(CardReader::init()), CardPunch::init());
    let (pair, _, snk, report) = card_pump(pair, scripted(&[0x07, 0x00]), CaptureSink::new());
    assert_eq!(report.fed(), 0);
    assert_eq!(report.feed_refused(), Some(CARD_END_OF_DATA));
    assert_eq!(CardReader::columns_waiting(pair.reader()), 0);
    let (_, len) = snk.captured();
    assert_eq!(len, 0);
}

#[test]
fn wide_column_drops_only_that_pair() {
    // 0x0234 feeds, 0xFFFF refuses (dropped), 0x0007 stays for the next
    // pump: the latch stops the feed, it does not skip ahead.
    let (pair, src, _, report) = card_pump(
        fresh_pair(),
        scripted(&[0x34, 0x02, 0xFF, 0xFF, 0x07, 0x00]),
        CaptureSink::new(),
    );
    assert_eq!(report, CardPumpReport::new(1, 0, Some(CARD_BAD_COLUMN)));
    assert_eq!(CardReader::columns_waiting(pair.reader()), 1);
    let (pair, _, _, report) = card_pump(
        CardPair::new(CardReader::init(), pair.punch()),
        src,
        CaptureSink::new(),
    );
    assert_eq!(report, CardPumpReport::new(1, 0, None));
    let (got, _) = reader_column(pair.reader());
    assert_eq!(got, 0x0007);
}

#[test]
fn incomplete_trailing_pair_latches_bad_column() {
    // A low byte with no high byte never forms a column: it is dropped
    // and latched, and nothing is fed.
    let (pair, _, _, report) = card_pump(fresh_pair(), scripted(&[0x12]), CaptureSink::new());
    assert_eq!(report, CardPumpReport::new(0, 0, Some(CARD_BAD_COLUMN)));
    assert_eq!(CardReader::columns_waiting(pair.reader()), 0);
}
