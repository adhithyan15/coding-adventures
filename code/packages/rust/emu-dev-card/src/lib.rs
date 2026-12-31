//! # emu-dev-card: VOS punched-card devices (VOS-008, EMU00 4.7)
//!
//! Two 80-column punched-card devices as [`emu_core::Device`]s for the
//! IBM 704 rung: [`CardReader`] (host feeds columns, board reads them
//! oldest first) and [`CardPunch`] (board writes bytes, host drains
//! them oldest first). A column is a 12-bit punch combination
//! (`0..=0xFFF`); anything wider is refused, never masked — a bad
//! column is a bug on whichever side sent it, and masking would hide
//! it. The punch is byte-dumb (the bus moves one byte per access), so
//! column reassembly and range validation live with the host driver.
//!
//! The bus moves one byte per unit access, so each column travels as two
//! consecutive bytes, low first; the 704's I/O orders reassemble columns.
//! The window holds [`CARD_WINDOW_BYTES`] bytes (two full cards), and the
//! host [`seal`](CardReader::seal)s the deck when no more columns are
//! coming. The reader follows EMU00 4.7: reads come in order, each once;
//! an empty window refuses with [`CARD_READER_EMPTY`] while the host may
//! still feed (a refill, not EOF); once the host seals the deck and the
//! window drains, reads refuse with [`CARD_END_OF_DATA`] and the state no
//! longer advances. Feeding after the seal refuses with the same code.
//!
//! Everything is by value and every operation is total. Refusal codes
//! continue the device series (`0xF0` bad offset, `0xF1`/`0xF2` console,
//! `0xF3`..`0xF9` paper tape): `0xFA`..`0xFE` here, `0xFF` stays the
//! bus's out-of-band marker. The five-code budget fits the reader alone,
//! so the punch shares two values with it: `CARD_PUNCH_FULL` is
//! `CARD_READER_FULL` (one window-full signal, disambiguated by the
//! operation) and `CARD_WRITE_ONLY` is `CARD_READ_ONLY` (one
//! wrong-direction signal, disambiguated by the device address).
//!
//! Class C (like `emu-core`, EMU00 3.3): no `unsafe`, no loops except
//! `for i in 0..K`, no division or remainder, no panic path, shifts by
//! literal amounts only, no heap types, no floats.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::arithmetic_side_effects)]

use emu_core::{Device, UnitReply, UnitReq, Width};

/// Columns per punched card: the IBM 80-column format.
pub const CARD_COLS_PER_CARD: usize = 80;
/// Full cards in the window: two, so a feed-while-reading deck never
/// stalls the board mid-card.
pub const CARD_WINDOW_CARDS: usize = 2;
/// Reader window capacity in bytes: two cards of 80 columns, two bytes
/// (low first) per 12-bit column.
pub const CARD_WINDOW_BYTES: usize = CARD_WINDOW_CARDS * CARD_COLS_PER_CARD * 2;

/// Largest 12-bit column value. Anything wider is refused, never masked.
pub const CARD_COL_MAX: u16 = 0xFFF;

/// Refusal code: the reader window is empty but unsealed; the host may
/// still feed. A refill, not EOF.
pub const CARD_READER_EMPTY: u8 = 0xFA;
/// Refusal code: the deck is sealed and drained; no read will ever
/// succeed again.
pub const CARD_END_OF_DATA: u8 = 0xFB;
/// Refusal code: a column value above [`CARD_COL_MAX`]. The state is
/// unchanged.
pub const CARD_BAD_COLUMN: u8 = 0xFC;
/// Refusal code: a guest store to the reader. The reader is read-only;
/// the host feeds it with [`CardReader::feed`].
pub const CARD_READ_ONLY: u8 = 0xFD;
/// Refusal code: a host feed that does not fit the window; the board
/// must read first. The state is unchanged.
pub const CARD_READER_FULL: u8 = 0xFE;

/// Refusal code: a guest store to a full punch window; the host must
/// drain first. The state is unchanged. Shares its value with
/// [`CARD_READER_FULL`]: the five-code budget (`0xFA`..`0xFE`) fits one
/// window-full signal, and the operation disambiguates — a `feed`
/// refusal concerns the reader window, a store refusal the punch
/// window. The two devices never share a window.
pub const CARD_PUNCH_FULL: u8 = CARD_READER_FULL;

/// Refusal code: a guest load from the punch. The punch is write-only;
/// the host drains it with [`CardPunch::drain`]. Shares its value with
/// [`CARD_READ_ONLY`]: one wrong-direction signal, disambiguated by the
/// device address — a store to the reader, a load from the punch.
pub const CARD_WRITE_ONLY: u8 = CARD_READ_ONLY;

// ---------------------------------------------------------------------------
// Reader
// ---------------------------------------------------------------------------

/// Reader state. Fields are private: only [`CardReader`] makes or
/// changes them (VOS02 rule 2, via the trait), plus
/// [`CardReader::feed`] and [`CardReader::seal`] for the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardReaderState {
    bytes: [u8; CARD_WINDOW_BYTES],
    head: u16,
    len: u16,
    sealed: bool,
}

/// 80-column punched-card reader. Single port at offset zero; declares
/// only the byte width, so wider bus requests fail closed as
/// `WidthUnsupported` instead of splitting a column across accesses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardReader;

impl Device for CardReader {
    type State = CardReaderState;

    fn size() -> u64 {
        1
    }

    fn init() -> CardReaderState {
        CardReaderState {
            bytes: [0; CARD_WINDOW_BYTES],
            head: 0,
            len: 0,
            sealed: false,
        }
    }

    fn supports_width(width: Width) -> bool {
        width.units() == 1
    }

    fn access(state: CardReaderState, req: UnitReq, _tick: u64) -> (UnitReply, CardReaderState) {
        if req.offset() != 0 {
            return (UnitReply::new(0, false, Some(0xF0)), state);
        }
        match req.put() {
            Some(_) => (UnitReply::new(0, false, Some(CARD_READ_ONLY)), state),
            None => CardReader::read(state),
        }
    }
}

impl CardReader {
    /// Bytes waiting in the window (two per fed column).
    pub const fn window_len(state: CardReaderState) -> u16 {
        state.len
    }

    /// Whole columns waiting in the window. A shift, not a division:
    /// the window always holds complete low-first pairs.
    pub const fn columns_waiting(state: CardReaderState) -> u16 {
        state.len >> 1
    }

    /// Whether the host has sealed the deck (no more columns coming).
    pub const fn is_sealed(state: CardReaderState) -> bool {
        state.sealed
    }

    /// Read one byte: the oldest unread byte of the oldest unread
    /// column, or a refusal. An empty unsealed window refuses with
    /// [`CARD_READER_EMPTY`] (feed more); an empty sealed window
    /// refuses with [`CARD_END_OF_DATA`] and the state does not
    /// advance (EMU00 `tape_eof`).
    fn read(state: CardReaderState) -> (UnitReply, CardReaderState) {
        if state.len == 0 {
            let code = if state.sealed {
                CARD_END_OF_DATA
            } else {
                CARD_READER_EMPTY
            };
            return (UnitReply::new(0, false, Some(code)), state);
        }
        let mut data: u8 = 0;
        let mut bytes = state.bytes;
        // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
        #[allow(clippy::needless_range_loop)]
        for i in 0..CARD_WINDOW_BYTES {
            if i as u16 == state.head {
                data = bytes[i];
                bytes[i] = 0;
            }
        }
        // Wraps without remainder: the head is below the size, so one
        // increment stays in `u16` and one comparison folds it back.
        let head = if state.head.saturating_add(1) >= CARD_WINDOW_BYTES as u16 {
            0
        } else {
            state.head.saturating_add(1)
        };
        (
            UnitReply::new(data, false, None),
            CardReaderState {
                bytes,
                head,
                len: state.len.saturating_sub(1),
                ..state
            },
        )
    }

    /// Feed one host column into the window, low byte first. Returns
    /// the next state and the refusal code, or `None` when admitted.
    /// Range is checked first (malformed input is refused in every
    /// state), then the seal, then capacity.
    pub fn feed(state: CardReaderState, col: u16) -> (CardReaderState, Option<u8>) {
        if col > CARD_COL_MAX {
            return (state, Some(CARD_BAD_COLUMN));
        }
        if state.sealed {
            return (state, Some(CARD_END_OF_DATA));
        }
        if state.len as usize >= CARD_WINDOW_BYTES.saturating_sub(1) {
            return (state, Some(CARD_READER_FULL));
        }
        let mut bytes = state.bytes;
        // The tail is below twice the size (head and length each are),
        // so one comparison folds it back without remainder.
        let tail = state.head.saturating_add(state.len);
        let at = if tail >= CARD_WINDOW_BYTES as u16 {
            tail.saturating_sub(CARD_WINDOW_BYTES as u16)
        } else {
            tail
        } as usize;
        let (low, high) = ((col & 0xFF) as u8, (col >> 8) as u8);
        let next = if at.saturating_add(1) >= CARD_WINDOW_BYTES {
            0
        } else {
            at.saturating_add(1)
        };
        // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
        #[allow(clippy::needless_range_loop)]
        for i in 0..CARD_WINDOW_BYTES {
            if i == at {
                bytes[i] = low;
            }
            if i == next {
                bytes[i] = high;
            }
        }
        (
            CardReaderState {
                bytes,
                len: state.len.saturating_add(2),
                ..state
            },
            None,
        )
    }

    /// Seal the deck: no more columns are coming. Idempotent; sealing
    /// an empty window makes the next read end-of-data.
    pub const fn seal(state: CardReaderState) -> CardReaderState {
        CardReaderState {
            sealed: true,
            ..state
        }
    }
}

// ---------------------------------------------------------------------------
// Punch
// ---------------------------------------------------------------------------

/// Punch state. Fields are private: only [`CardPunch`] makes or changes
/// them (VOS02 rule 2, via the trait), plus [`CardPunch::drain`] for
/// the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardPunchState {
    bytes: [u8; CARD_WINDOW_BYTES],
    head: u16,
    len: u16,
}

/// 80-column punched-card punch. Single port at offset zero; declares
/// only the byte width, so wider bus requests fail closed as
/// `WidthUnsupported`.
///
/// The bus moves one byte per access, so a 12-bit column arrives as two
/// guest stores (low first) and leaves as two host-drained bytes. The
/// device is byte-dumb by necessity: it cannot see a whole column in one
/// access, so range validation lives with whoever reassembles the pair
/// (the host driver, or the 704 I/O orders in the next slice) — exactly
/// as the reader validates whole `u16` columns on `feed` because the
/// host passes them whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardPunch;

impl Device for CardPunch {
    type State = CardPunchState;

    fn size() -> u64 {
        1
    }

    fn init() -> CardPunchState {
        CardPunchState {
            bytes: [0; CARD_WINDOW_BYTES],
            head: 0,
            len: 0,
        }
    }

    fn supports_width(width: Width) -> bool {
        width.units() == 1
    }

    fn access(state: CardPunchState, req: UnitReq, _tick: u64) -> (UnitReply, CardPunchState) {
        if req.offset() != 0 {
            return (UnitReply::new(0, false, Some(0xF0)), state);
        }
        match req.put() {
            Some(v) => CardPunch::store(state, v),
            None => (UnitReply::new(0, false, Some(CARD_WRITE_ONLY)), state),
        }
    }
}

impl CardPunch {
    /// Bytes waiting in the window.
    pub const fn window_len(state: CardPunchState) -> u16 {
        state.len
    }

    /// Store one byte: append to the window, or refuse. A full window
    /// refuses with [`CARD_PUNCH_FULL`]. Either way a refusal changes
    /// nothing: backpressure, never silent loss (EMU00 `tape_full`).
    fn store(state: CardPunchState, byte: u8) -> (UnitReply, CardPunchState) {
        if state.len as usize >= CARD_WINDOW_BYTES {
            return (UnitReply::new(0, false, Some(CARD_PUNCH_FULL)), state);
        }
        let mut bytes = state.bytes;
        // The tail is below twice the size (head and length each are),
        // so one comparison folds it back without remainder.
        let tail = state.head.saturating_add(state.len);
        let at = if tail >= CARD_WINDOW_BYTES as u16 {
            tail.saturating_sub(CARD_WINDOW_BYTES as u16)
        } else {
            tail
        } as usize;
        // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
        #[allow(clippy::needless_range_loop)]
        for i in 0..CARD_WINDOW_BYTES {
            if i == at {
                bytes[i] = byte;
            }
        }
        (
            UnitReply::new(byte, false, None),
            CardPunchState {
                bytes,
                len: state.len.saturating_add(1),
                ..state
            },
        )
    }

    /// Drain one punched byte for the host: the oldest uncollected
    /// byte, or `None` when the window is empty (the host polls;
    /// emptiness is not an error). The host reassembles low-first
    /// pairs into columns and validates the 12-bit range there.
    pub fn drain(state: CardPunchState) -> (Option<u8>, CardPunchState) {
        if state.len == 0 {
            return (None, state);
        }
        let mut data: u8 = 0;
        let mut bytes = state.bytes;
        // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
        #[allow(clippy::needless_range_loop)]
        for i in 0..CARD_WINDOW_BYTES {
            if i as u16 == state.head {
                data = bytes[i];
                bytes[i] = 0;
            }
        }
        // Wraps without remainder: the head is below the size, so one
        // increment stays in `u16` and one comparison folds it back.
        let head = if state.head.saturating_add(1) >= CARD_WINDOW_BYTES as u16 {
            0
        } else {
            state.head.saturating_add(1)
        };
        (
            Some(data),
            CardPunchState {
                bytes,
                head,
                len: state.len.saturating_sub(1),
            },
        )
    }
}
