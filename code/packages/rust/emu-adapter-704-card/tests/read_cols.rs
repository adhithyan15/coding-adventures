//! VOS-008 slice 5: the 704 read order moves columns into words.
//!
//! Every claim is executed: a full order stores assembled words and
//! reports Complete; a short deck reports Refill with the moved count
//! and resumes where it stopped; a sealed deck reports EndOfData; an
//! out-of-range address errors before anything moves; a zero-word order
//! completes vacuously.

use emu_adapter_704_card::{read_cols, ReadReport, ReadStatus};
use emu_core::Device;
use emu_dev_card::CardReader;
use emu_host_card::CardPair;
use emu_host_console::{CaptureSink, ScriptSource, SCRIPT_BYTES};
use ibm704_simulator::IBM704Simulator;

fn scripted(pairs: &[u8]) -> ScriptSource {
    let mut buf = [0u8; SCRIPT_BYTES];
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
    CardPair::new(CardReader::init(), emu_dev_card::CardPunch::init())
}

#[test]
fn full_order_stores_assembled_words() {
    // Two triples, low column first: word0 = 0x001 | 0x002<<12 |
    // 0x003<<24 = 0x03002001; word1 = 0xABC | 0x000<<12 | 0x001<<24.
    let deck = [
        0x01, 0x00, 0x02, 0x00, 0x03, 0x00, //
        0xBC, 0x0A, 0x00, 0x00, 0x01, 0x00,
    ];
    let mut sim = IBM704Simulator::new();
    let (pair, _, _, report) = read_cols(
        &mut sim,
        fresh_pair(),
        scripted(&deck),
        CaptureSink::new(),
        100,
        2,
    )
    .expect("in-range order succeeds");
    assert_eq!(report, ReadReport::new(2, ReadStatus::Complete));
    assert_eq!(report.words_moved(), 2);
    assert_eq!(report.status(), ReadStatus::Complete);
    assert_eq!(sim.read_word(100).unwrap(), 0x0300_2001);
    assert_eq!(sim.read_word(101).unwrap(), 0x0100_0ABC);
    assert_eq!(CardReader::columns_waiting(pair.reader()), 0);
}

#[test]
fn short_deck_reports_refill_and_resumes() {
    // One triple plus one column: the first order stores one word and
    // stops; the leftover column waits in the window for the next
    // order, which completes it with fresh deck.
    let mut sim = IBM704Simulator::new();
    let (pair, _src, snk, report) = read_cols(
        &mut sim,
        fresh_pair(),
        scripted(&[0x01, 0x00, 0x02, 0x00, 0x03, 0x00, 0x04, 0x00]),
        CaptureSink::new(),
        10,
        2,
    )
    .expect("in-range order succeeds");
    assert_eq!(report, ReadReport::new(1, ReadStatus::Refill));
    assert_eq!(report.words_moved(), 1);
    assert_eq!(report.status(), ReadStatus::Refill);
    assert_eq!(sim.read_word(10).unwrap(), 0x0300_2001);
    // Resume: the waiting 0x004 plus two fresh columns finishes word
    // two (0x004 | 0x005<<12 | 0x006<<24 = 0x06005004).
    let (pair, _, _, report) = read_cols(
        &mut sim,
        pair,
        scripted(&[0x05, 0x00, 0x06, 0x00]),
        snk,
        11,
        1,
    )
    .expect("in-range order succeeds");
    assert_eq!(report, ReadReport::new(1, ReadStatus::Complete));
    assert_eq!(sim.read_word(11).unwrap(), 0x0600_5004);
    assert_eq!(CardReader::columns_waiting(pair.reader()), 0);
}

#[test]
fn sealed_deck_reports_end_of_data() {
    let pair = CardPair::new(
        CardReader::seal(CardReader::init()),
        emu_dev_card::CardPunch::init(),
    );
    let mut sim = IBM704Simulator::new();
    let (pair, _, _, report) = read_cols(
        &mut sim,
        pair,
        ScriptSource::new(),
        CaptureSink::new(),
        0,
        1,
    )
    .expect("in-range order succeeds");
    assert_eq!(report, ReadReport::new(0, ReadStatus::EndOfData));
    assert_eq!(CardReader::columns_waiting(pair.reader()), 0);
}

#[test]
fn out_of_range_errors_before_anything_moves() {
    let mut sim = IBM704Simulator::new();
    let before = sim.read_word(0).unwrap();
    let err = read_cols(
        &mut sim,
        fresh_pair(),
        scripted(&[0x01, 0x00, 0x02, 0x00, 0x03, 0x00]),
        CaptureSink::new(),
        usize::MAX,
        1,
    )
    .expect_err("out-of-range order fails");
    let _ = err;
    // Nothing moved: word zero is untouched.
    assert_eq!(sim.read_word(0).unwrap(), before);
}

#[test]
fn zero_word_order_completes_vacuously() {
    let mut sim = IBM704Simulator::new();
    let (pair, _, _, report) = read_cols(
        &mut sim,
        fresh_pair(),
        ScriptSource::new(),
        CaptureSink::new(),
        0,
        0,
    )
    .expect("zero-word order succeeds");
    assert_eq!(report, ReadReport::new(0, ReadStatus::Complete));
    assert_eq!(CardReader::columns_waiting(pair.reader()), 0);
}
