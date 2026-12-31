//! VOS-008 slice 7: the whole card path composes.
//!
//! One deck proves the stack end to end: scripted deck bytes feed the
//! reader through the pump, `read_cols` stores simulator words, and
//! `write_cols` plus a pump drain returns the exact original bytes.
//! Nothing in between invents, drops, or reorders a byte — the reader,
//! the adapter triples, the simulator words, and the punch window all
//! agree on low-first order. A partial deck proves the path degrades
//! the specified way: the short read reports `(moved, Refill)`, the
//! resumed read completes, and the round-trip still closes.

use emu_adapter_704_card::{read_cols, write_cols};
use emu_dev_card::{CardPunch, CardReader};
use emu_host_card::{card_pump, CardPair};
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
    use emu_core::Device;
    CardPair::new(CardReader::init(), CardPunch::init())
}

// Four triples over the full 12-bit range, low byte first.
const DECK: [u8; 24] = [
    0x01, 0x00, 0x02, 0x00, 0x03, 0x00, //
    0xBC, 0x0A, 0x00, 0x00, 0x01, 0x00, //
    0xFF, 0x0F, 0x00, 0x00, 0x00, 0x00, //
    0x00, 0x00, 0x00, 0x08, 0x00, 0x04,
];

const WORDS: [u64; 4] = [0x0300_2001, 0x0100_0ABC, 0x0000_0FFF, 0x400800000];

#[test]
fn deck_to_words_to_deck_round_trips() {
    let mut sim = IBM704Simulator::new();
    // Deck bytes → simulator words.
    let (pair, _, _, read) = read_cols(
        &mut sim,
        fresh_pair(),
        scripted(&DECK),
        CaptureSink::new(),
        0,
        4,
    )
    .expect("full deck reads");
    assert_eq!(
        (read.words_moved(), read.status()),
        (4, emu_adapter_704_card::ReadStatus::Complete)
    );
    for (i, want) in WORDS.iter().enumerate() {
        assert_eq!(sim.read_word(i).unwrap(), *want, "word {i}");
    }
    // Simulator words → punch window → drained bytes.
    let (pair, written) = write_cols(&sim, pair, 0, 4).expect("full deck writes");
    assert_eq!(
        (written.words_moved(), written.status()),
        (4, emu_adapter_704_card::WriteStatus::Complete)
    );
    let (pair, _, snk, _) = card_pump(pair, ScriptSource::new(), CaptureSink::new());
    assert_eq!(CardPunch::window_len(pair.punch()), 0);
    let (bytes, len) = snk.captured();
    assert_eq!(len as usize, DECK.len());
    assert_eq!(&bytes[..DECK.len()], &DECK);
}

#[test]
fn short_deck_round_trips_after_resume() {
    // Nine columns (three triples) plus two stray columns: the first
    // order moves three words and reports Refill, keeping the partial
    // triple windowed; one fresh column completes it, and the twelve
    // written columns drain byte-identical to the whole stream.
    let mut deck = DECK[..20].to_vec();
    deck.extend_from_slice(&[0x07, 0x00]);
    let fresh = [0x09, 0x00];
    let mut sim = IBM704Simulator::new();
    let (pair, _, _, read) = read_cols(
        &mut sim,
        fresh_pair(),
        scripted(&deck),
        CaptureSink::new(),
        0,
        4,
    )
    .expect("in-range");
    assert_eq!(
        (read.words_moved(), read.status()),
        (3, emu_adapter_704_card::ReadStatus::Refill)
    );
    // The window holds triple 4's first two columns (0x000, 0x007);
    // the fresh 0x009 closes it: 0x000 | 0x007<<12 | 0x009<<24.
    let (pair, _, _, read) =
        read_cols(&mut sim, pair, scripted(&fresh), CaptureSink::new(), 3, 1).expect("in-range");
    assert_eq!(
        (read.words_moved(), read.status()),
        (1, emu_adapter_704_card::ReadStatus::Complete)
    );
    assert_eq!(sim.read_word(3).unwrap(), 0x0900_7000);
    let (pair, written) = write_cols(&sim, pair, 0, 4).expect("fits");
    assert_eq!(written.words_moved(), 4);
    let (pair, _, snk, _) = card_pump(pair, ScriptSource::new(), CaptureSink::new());
    assert_eq!(CardPunch::window_len(pair.punch()), 0);
    let mut stream = deck.clone();
    stream.extend_from_slice(&fresh);
    let (bytes, len) = snk.captured();
    assert_eq!(len as usize, stream.len());
    assert_eq!(&bytes[..stream.len()], &stream[..]);
}
