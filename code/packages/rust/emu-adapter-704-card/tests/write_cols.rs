//! VOS-008 slice 6: the 704 write order splits words into columns.
//!
//! Every claim is executed: a full order feeds low-first triples and
//! reports Complete; an order past the window's free room moves nothing
//! and reports Full; an out-of-range address errors before anything
//! moves; a zero-word order completes vacuously; and a write followed
//! by a pump drain round-trips the exact bytes (the driver flow).

use emu_adapter_704_card::{write_cols, WriteReport, WriteStatus};
use emu_dev_card::{CardPunch, CardReader};
use emu_host_card::{card_pump, CardPair};
use emu_host_console::{CaptureSink, ScriptSource};
use ibm704_simulator::IBM704Simulator;

fn fresh_pair() -> CardPair {
    use emu_core::Device;
    CardPair::new(CardReader::init(), CardPunch::init())
}

fn sim_with(words: &[u64], origin: usize) -> IBM704Simulator {
    let mut sim = IBM704Simulator::new();
    sim.load_words(words, origin).expect("in-range test load");
    sim
}

#[test]
fn full_order_feeds_low_first_triples() {
    // word0 = 0x001 | 0x002<<12 | 0x003<<24; word1 = 0xABC | 0x000<<12
    // | 0x001<<24.
    let sim = sim_with(&[0x0300_2001, 0x0100_0ABC], 50);
    let (pair, report) = write_cols(&sim, fresh_pair(), 50, 2).expect("in-range order succeeds");
    assert_eq!(report, WriteReport::new(2, WriteStatus::Complete));
    assert_eq!(report.words_moved(), 2);
    assert_eq!(report.status(), WriteStatus::Complete);
    assert_eq!(CardPunch::window_len(pair.punch()), 12);
    // Drain through the pump (the driver flow) and check every byte.
    let (pair, _, snk, _) = card_pump(pair, ScriptSource::new(), CaptureSink::new());
    assert_eq!(CardPunch::window_len(pair.punch()), 0);
    let (bytes, len) = snk.captured();
    assert_eq!(len, 12);
    assert_eq!(
        &bytes[..12],
        &[
            0x01, 0x00, 0x02, 0x00, 0x03, 0x00, //
            0xBC, 0x0A, 0x00, 0x00, 0x01, 0x00,
        ]
    );
}

#[test]
fn write_past_capacity_moves_nothing() {
    // The window holds two cards (320 bytes). 53 words fill 318 of
    // them; one more word needs 6 but only 2 are free: (0, Full) and
    // the window is untouched.
    let sim = sim_with(&[0; 54], 0);
    let (pair, report) = write_cols(&sim, fresh_pair(), 0, 53).expect("fits");
    assert_eq!(report, WriteReport::new(53, WriteStatus::Complete));
    assert_eq!(CardPunch::window_len(pair.punch()), 318);
    let (pair, report) = write_cols(&sim, pair, 53, 1).expect("Full is a report, not an error");
    assert_eq!(report, WriteReport::new(0, WriteStatus::Full));
    assert_eq!(report.words_moved(), 0);
    assert_eq!(report.status(), WriteStatus::Full);
    assert_eq!(CardPunch::window_len(pair.punch()), 318);
}

#[test]
fn exact_fit_completes() {
    // Two raw bytes prefill the window, so 53 words need exactly the
    // 318 free bytes: the `need > free` boundary takes the Complete
    // path, and 54 words (324 > 318) report Full.
    use emu_core::{Device, UnitReq};
    let mut pair = fresh_pair();
    for b in [0xAA, 0xBB] {
        let (reply, next) = CardPunch::access(pair.punch(), UnitReq::new(0, Some(b)), 0);
        assert!(reply.refused().is_none());
        pair = CardPair::new(pair.reader(), next);
    }
    let sim = sim_with(&[0; 54], 0);
    let (pair, report) = write_cols(&sim, pair, 0, 53).expect("exact fit completes");
    assert_eq!(report, WriteReport::new(53, WriteStatus::Complete));
    assert_eq!(CardPunch::window_len(pair.punch()), 320);
    let (_, report) = write_cols(&sim, fresh_pair(), 0, 54).expect("Full is a report");
    assert_eq!(report, WriteReport::new(0, WriteStatus::Full));
}

#[test]
fn out_of_range_errors_before_anything_moves() {
    let sim = sim_with(&[1], 0);
    let err = write_cols(&sim, fresh_pair(), usize::MAX, 1).expect_err("out-of-range order fails");
    let _ = err;
    // Nothing moved: word zero is untouched and no pair state exists
    // to check (the call consumed nothing observable).
    assert_eq!(sim.read_word(0).unwrap(), 1);
}

#[test]
fn zero_word_order_completes_vacuously() {
    let sim = IBM704Simulator::new();
    let (pair, report) = write_cols(&sim, fresh_pair(), 0, 0).expect("zero-word order succeeds");
    assert_eq!(report, WriteReport::new(0, WriteStatus::Complete));
    assert_eq!(CardPunch::window_len(pair.punch()), 0);
}
