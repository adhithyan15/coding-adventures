//! # emu-adapter-704-card: the IBM 704 card orders (VOS-008, EMU00 4.7.1)
//!
//! The read half of the contract: [`read_cols`] pulls `3k` columns
//! oldest-first through the card pair and stores `k` words, low column
//! first (`w = c0 | (c1 << 12) | (c2 << 24)`). The write half
//! (`WRITE_COLS`) is a later slice.
//!
//! Layering: the [`emu_host_card`] pump moves deck bytes into the reader
//! window (validating whole columns at feed time); this adapter drains
//! the window as triples and writes simulator words. Punch-side bytes
//! are drained transparently by the same pump calls; their reassembly
//! and validation stay with the write half.
//!
//! ## Reports and errors
//!
//! Device conditions ride in the [`ReadReport`]: `Complete` (all `k`
//! words moved), `Refill` (the unsealed window cannot supply a whole
//! triple — feed more deck and resume), `EndOfData` (sealed and drained,
//! EMU00 `tape_eof`). A move never consumes a partial triple. Caller
//! bugs (an address range outside simulator memory) are `Err` before
//! anything moves: the range is probed up front, so an error leaves
//! pair, source, and simulator untouched.
//!
//! Card framing (how many columns make a deck position, 72 by default)
//! is a driver concern above this layer: the orders count columns, and
//! the deck source decides the geometry.

#![forbid(unsafe_code)]
#![deny(clippy::arithmetic_side_effects)]

use emu_core::{Device, UnitReq};
use emu_dev_card::{CardPunch, CardReader, CardReaderState};
use emu_host_card::{card_pump, CardPair};
use emu_host_console::{ByteSink, ByteSource};
use ibm704_simulator::{IBM704Error, IBM704Simulator};

/// Bytes per word on the wire: three low-first column pairs.
const BYTES_PER_WORD: u16 = 6;

/// How a card read ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadStatus {
    /// All requested words moved.
    Complete,
    /// The unsealed window cannot supply a whole triple; feed more
    /// deck and resume. `words_moved` triples already stored stay
    /// stored.
    Refill,
    /// The deck is sealed and drained; no further read will succeed.
    EndOfData,
}

/// What one `READ_COLS` order did. Fields are private with getters
/// (VOS02 rule 2, like every other value here).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadReport {
    /// Words stored into simulator memory.
    words_moved: u16,
    /// How the order ended.
    status: ReadStatus,
}

impl ReadReport {
    /// The report of one order.
    pub const fn new(words_moved: u16, status: ReadStatus) -> ReadReport {
        ReadReport {
            words_moved,
            status,
        }
    }

    /// Words stored into simulator memory.
    pub const fn words_moved(self) -> u16 {
        self.words_moved
    }

    /// How the order ended.
    pub const fn status(self) -> ReadStatus {
        self.status
    }
}

/// Read `words` card words into simulator memory at `addr`.
///
/// The pair, the deck source, and the sink thread through by value;
/// only the simulator is borrowed. The address range is probed before
/// anything moves, so `Err` (out of range) changes nothing. A zero-word
/// order completes vacuously.
pub fn read_cols<Src: ByteSource, Snk: ByteSink>(
    sim: &mut IBM704Simulator,
    mut pair: CardPair,
    mut src: Src,
    mut snk: Snk,
    addr: usize,
    words: u16,
) -> Result<(CardPair, Src, Snk, ReadReport), IBM704Error> {
    // Probe the whole range up front: the last word must exist, so
    // every word does (memory is contiguous). Zero words skip the
    // probe — there is nothing to store. Checked arithmetic throughout:
    // an overflow is an out-of-range address, not a panic.
    if words > 0 {
        // Probe both ends with the simulator's own errors (real
        // address and capacity); contiguity covers everything between.
        sim.read_word(addr)?;
        let last = addr
            .checked_add(words.checked_sub(1).expect("words is nonzero") as usize)
            .ok_or(IBM704Error::AddressOutOfRange {
                address: addr,
                capacity: 0,
            })?;
        sim.read_word(last)?;
    }
    let mut moved: u16 = 0;
    // Each pass either stores a triple (progress) or stops the order,
    // so this loop always terminates.
    while moved < words {
        // Store every waiting triple first: a short deck still moves
        // what a whole triple allows (EMU00 `card_read_short`).
        while moved < words && CardReader::window_len(pair.reader()) >= BYTES_PER_WORD {
            let mut cols = [0u16; 3];
            for c in 0..3u16 {
                let (low, reader) = take_byte(pair.reader());
                let (high, reader) = take_byte(reader);
                pair = CardPair::new(reader, pair.punch());
                cols[c as usize] = (low as u16) | ((high as u16) << 8);
            }
            let word = (cols[0] as u64) | ((cols[1] as u64) << 12) | ((cols[2] as u64) << 24);
            sim.write_word(
                addr.checked_add(moved as usize)
                    .expect("range probed above"),
                word,
            )
            .expect("range probed above");
            moved = moved.saturating_add(1);
        }
        if moved >= words {
            break;
        }
        // Fewer than six bytes wait: feed more deck. A pump that feeds
        // nothing ends the order — sealed means end-of-data, anything
        // else means the host must supply more deck (refill).
        let pumped = card_pump(pair, src, snk);
        pair = pumped.0;
        src = pumped.1;
        snk = pumped.2;
        if pumped.3.fed() == 0 {
            let status = if CardReader::is_sealed(pair.reader()) {
                ReadStatus::EndOfData
            } else {
                ReadStatus::Refill
            };
            return Ok((pair, src, snk, ReadReport::new(moved, status)));
        }
    }
    Ok((pair, src, snk, ReadReport::new(moved, ReadStatus::Complete)))
}

/// How a card write ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteStatus {
    /// All requested words reached the punch window.
    Complete,
    /// The order needs more window than is free: nothing moved, the
    /// driver must pump-drain first and retry with a fitting `k`
    /// (EMU00 `card_write_full`, `tape_full`).
    Full,
}

/// What one `WRITE_COLS` order did. Fields are private with getters,
/// like every other value here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WriteReport {
    /// Words split into the punch window.
    words_moved: u16,
    /// How the order ended.
    status: WriteStatus,
}

impl WriteReport {
    /// The report of one order.
    pub const fn new(words_moved: u16, status: WriteStatus) -> WriteReport {
        WriteReport {
            words_moved,
            status,
        }
    }

    /// Words split into the punch window.
    pub const fn words_moved(self) -> u16 {
        self.words_moved
    }

    /// How the order ended.
    pub const fn status(self) -> WriteStatus {
        self.status
    }
}

/// Split `words` simulator words at `addr` low-first into the punch
/// window (`WRITE_COLS k` → `3k` column bytes in order).
///
/// Atomic batches: the whole order either fits the window's free room
/// or nothing moves (`(0, Full)`). The adapter never drains mid-order —
/// draining is the driver's job (`card_pump` between orders), which is
/// what makes "moves nothing" true by construction rather than by
/// rollback. The address range is probed before anything moves, so
/// `Err` (out of range) changes nothing; the simulator is only read.
/// A zero-word order completes vacuously.
pub fn write_cols(
    sim: &IBM704Simulator,
    mut pair: CardPair,
    addr: usize,
    words: u16,
) -> Result<(CardPair, WriteReport), IBM704Error> {
    // Probe the whole range up front (same shape as `read_cols`): the
    // last word must exist, so every word does. Zero words skip the
    // probe — there is nothing to store.
    if words > 0 {
        sim.read_word(addr)?;
        let last = addr
            .checked_add(words.checked_sub(1).expect("words is nonzero") as usize)
            .ok_or(IBM704Error::AddressOutOfRange {
                address: addr,
                capacity: 0,
            })?;
        sim.read_word(last)?;
    }
    // The batch size in bytes; saturating (words fits u16, so this
    // never saturates in practice, and saturation fails closed).
    let need = usize::from(words).saturating_mul(BYTES_PER_WORD as usize);
    let free = emu_dev_card::CARD_WINDOW_BYTES
        .saturating_sub(CardPunch::window_len(pair.punch()) as usize);
    if need > free {
        return Ok((pair, WriteReport::new(0, WriteStatus::Full)));
    }
    let mut moved: u16 = 0;
    while moved < words {
        let word = sim.read_word(
            addr.checked_add(moved as usize)
                .expect("range probed above"),
        )?;
        let cols = [
            (word & 0xFFF) as u16,
            ((word >> 12) & 0xFFF) as u16,
            ((word >> 24) & 0xFFF) as u16,
        ];
        for c in cols {
            // Low byte first; the room check above admits every store,
            // so a refusal here means the check is broken — fail closed.
            let (reply, next) =
                CardPunch::access(pair.punch(), UnitReq::new(0, Some((c & 0xFF) as u8)), 0);
            assert!(
                reply.refused().is_none(),
                "punch store refused after the room check"
            );
            pair = CardPair::new(pair.reader(), next);
            let (reply, next) =
                CardPunch::access(pair.punch(), UnitReq::new(0, Some((c >> 8) as u8)), 0);
            assert!(
                reply.refused().is_none(),
                "punch store refused after the room check"
            );
            pair = CardPair::new(pair.reader(), next);
        }
        moved = moved.saturating_add(1);
    }
    Ok((pair, WriteReport::new(moved, WriteStatus::Complete)))
}

/// Take one window byte. The caller feeds until six bytes wait and takes
/// exactly six, so the window cannot run dry mid-triple; a refusal here
/// means the feed loop above is broken, and broken invariants fail
/// closed (the simulator precedent is `expect("architectural memory
/// size is valid")`).
fn take_byte(reader: CardReaderState) -> (u8, CardReaderState) {
    let (reply, next) = CardReader::access(reader, UnitReq::new(0, None), 0);
    match reply.refused() {
        None => (reply.data(), next),
        Some(code) => panic!("card window underflow after the feed loop ({code:#04X})"),
    }
}
