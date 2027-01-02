//! VOS-006b slice 2: the tape pump moves frames both ways.
//!
//! Every claim is executed: an empty tape pair pumps nothing; feeding
//! fills the window in order and draining empties the punch in order;
//! a full window keeps untaken bytes in the source; a sealed tape
//! latches end-of-data; a wide frame latches bad-frame and drops only
//! that byte; an empty punch drains nothing.

use emu_core::{Device, UnitReq};
use emu_dev_tape::{
    TapePunch, TapePunchState, TapeReader, TapeReaderState, TAPE_BAD_FRAME, TAPE_END_OF_DATA,
};
use emu_host_console::{CaptureSink, ScriptSource, SCRIPT_BYTES};
use emu_host_tape::{tape_pump, TapePair, TapePumpReport};

fn scripted(frames: &[u8]) -> ScriptSource {
    let mut buf = [0u8; SCRIPT_BYTES];
    // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
    #[allow(clippy::needless_range_loop)]
    for i in 0..SCRIPT_BYTES {
        if i < frames.len() {
            buf[i] = frames[i];
        }
    }
    let (src, dropped) = ScriptSource::new().script(buf, frames.len() as u16);
    assert_eq!(dropped, 0);
    src
}

fn fresh_pair() -> TapePair {
    TapePair::new(TapeReader::init(), TapePunch::init())
}

fn punch_store(state: TapePunchState, frame: u8) -> TapePunchState {
    let (reply, next) = TapePunch::access(state, UnitReq::new(0, Some(frame)), 0);
    assert!(reply.refused().is_none());
    next
}

fn reader_take(state: TapeReaderState) -> (u8, TapeReaderState) {
    let (reply, next) = TapeReader::access(state, UnitReq::new(0, None), 0);
    assert!(reply.refused().is_none());
    (reply.data(), next)
}

#[test]
fn empty_pair_pumps_nothing() {
    let (pair, _, snk, report) = tape_pump(fresh_pair(), ScriptSource::new(), CaptureSink::new());
    assert_eq!(report, TapePumpReport::new(0, 0, None));
    assert_eq!(report.fed(), 0);
    assert_eq!(report.drained(), 0);
    assert_eq!(report.feed_refused(), None);
    assert_eq!(TapeReader::window_len(pair.reader()), 0);
    assert_eq!(TapePunch::window_len(pair.punch()), 0);
    let (_, len) = snk.captured();
    assert_eq!(len, 0);
}

#[test]
fn feed_then_drain_round_trip() {
    let mut pair = fresh_pair();
    pair = TapePair::new(pair.reader(), punch_store(pair.punch(), 3));
    pair = TapePair::new(pair.reader(), punch_store(pair.punch(), 30));
    let (pair, _, snk, report) = tape_pump(pair, scripted(&[5, 9]), CaptureSink::new());
    assert_eq!(report, TapePumpReport::new(2, 2, None));
    let (bytes, len) = snk.captured();
    assert_eq!(len, 2);
    assert_eq!(&bytes[0..2], &[3, 30]);
    // The fed frames sit in the reader window, oldest first.
    let (mut reader, punch) = (pair.reader(), pair.punch());
    assert_eq!(TapePunch::window_len(punch), 0);
    for want in [5u8, 9u8] {
        let (got, next) = reader_take(reader);
        assert_eq!(got, want);
        reader = next;
    }
    assert_eq!(TapeReader::window_len(reader), 0);
}

#[test]
fn full_window_keeps_untaken_frames_in_source() {
    // 100 scripted frames but room for 64: the pump takes 64 and rides
    // the other 36 back out in the returned source.
    let mut src = ScriptSource::new();
    for i in 0..100u16 {
        let (next, admitted) = src.push((i % 32) as u8);
        assert!(admitted);
        src = next;
    }
    let (pair, src, _, report) = tape_pump(fresh_pair(), src, CaptureSink::new());
    assert_eq!(report, TapePumpReport::new(64, 0, None));
    assert_eq!(TapeReader::window_len(pair.reader()), 64);
    // The 36 untaken frames are still in the source: a fresh reader
    // takes exactly them on the next pump.
    let (pair2, _, _, report2) = tape_pump(
        TapePair::new(TapeReader::init(), pair.punch()),
        src,
        CaptureSink::new(),
    );
    assert_eq!(report2, TapePumpReport::new(36, 0, None));
    assert_eq!(TapeReader::window_len(pair2.reader()), 36);
}

#[test]
fn sealed_tape_latches_end_of_data() {
    let pair = TapePair::new(TapeReader::seal(TapeReader::init()), TapePunch::init());
    let (pair, _, snk, report) = tape_pump(pair, scripted(&[7]), CaptureSink::new());
    assert_eq!(report.fed(), 0);
    assert_eq!(report.feed_refused(), Some(TAPE_END_OF_DATA));
    assert_eq!(TapeReader::window_len(pair.reader()), 0);
    let (_, len) = snk.captured();
    assert_eq!(len, 0);
}

#[test]
fn wide_frame_drops_only_that_byte() {
    // 5 feeds, 99 refuses (dropped), 7 stays for the next pump.
    let (pair, src, _, report) = tape_pump(fresh_pair(), scripted(&[5, 99, 7]), CaptureSink::new());
    assert_eq!(report, TapePumpReport::new(1, 0, Some(TAPE_BAD_FRAME)));
    assert_eq!(TapeReader::window_len(pair.reader()), 1);
    let (pair, _, _, report) = tape_pump(
        TapePair::new(TapeReader::init(), pair.punch()),
        src,
        CaptureSink::new(),
    );
    assert_eq!(report, TapePumpReport::new(1, 0, None));
    let (frame, _) = reader_take(pair.reader());
    assert_eq!(frame, 7);
}

#[test]
fn prefilled_window_breaks_before_taking() {
    // A full reader keeps every scripted frame in the source: the pump's
    // first room check breaks before taking anything. Draining the window
    // through the bus side then lets the next pump take them, proving the
    // source still holds them.
    let mut reader = TapeReader::init();
    for i in 0..64u16 {
        let (next, refused) = TapeReader::feed(reader, (i % 32) as u8);
        assert_eq!(refused, None);
        reader = next;
    }
    assert_eq!(TapeReader::window_len(reader), 64);
    let pair = TapePair::new(reader, TapePunch::init());
    let (pair, src, _, report) = tape_pump(pair, scripted(&[7, 8]), CaptureSink::new());
    assert_eq!(report, TapePumpReport::new(0, 0, None));
    assert_eq!(TapeReader::window_len(pair.reader()), 64);
    let (mut reader, punch) = (pair.reader(), pair.punch());
    for _ in 0..64 {
        let (_, next) = reader_take(reader);
        reader = next;
    }
    let (pair, _, _, report) = tape_pump(TapePair::new(reader, punch), src, CaptureSink::new());
    assert_eq!(report, TapePumpReport::new(2, 0, None));
    let mut reader = pair.reader();
    for want in [7u8, 8u8] {
        let (got, next) = reader_take(reader);
        assert_eq!(got, want);
        reader = next;
    }
}

#[test]
fn empty_punch_drains_nothing() {
    let (pair, _, snk, report) = tape_pump(fresh_pair(), ScriptSource::new(), CaptureSink::new());
    assert_eq!(report.drained(), 0);
    assert_eq!(TapePunch::window_len(pair.punch()), 0);
    let (_, len) = snk.captured();
    assert_eq!(len, 0);
}

#[test]
fn wrapped_tail_replays_in_order() {
    // Fill the punch, drain 62 through the host side (the head
    // advances), store five more (the tail wraps past the window end):
    // the pump drains the replay oldest first across the wrap. The bus
    // side is write-only, so the pre-drain uses `drain` directly.
    let mut punch = TapePunch::init();
    for i in 0..64u16 {
        punch = punch_store(punch, (i % 32) as u8);
    }
    for _ in 0..62 {
        let (_, next) = TapePunch::drain(punch);
        punch = next;
    }
    for f in [1u8, 2u8, 4u8, 8u8, 16u8] {
        punch = punch_store(punch, f);
    }
    let pair = TapePair::new(TapeReader::init(), punch);
    let (_, _, snk, report) = tape_pump(pair, ScriptSource::new(), CaptureSink::new());
    assert_eq!(report.drained(), 7);
    let (bytes, len) = snk.captured();
    assert_eq!(len, 7);
    assert_eq!(&bytes[0..7], &[30, 31, 1, 2, 4, 8, 16]);
}
