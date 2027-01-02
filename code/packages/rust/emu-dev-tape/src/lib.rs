//! # emu-dev-tape: VOS paper-tape reader and punch (VOS-006b, EMU00 4.7)
//!
//! Two 5-hole paper-tape devices as [`emu_core::Device`]s for the EDSAC
//! rung: [`TapeReader`] (host feeds frames, board reads them oldest
//! first) and [`TapePunch`] (board writes frames, host drains them
//! oldest first). A frame is a 5-bit row (`0..=31`); anything wider is
//! refused, never masked — a bad row is a bug on whichever side sent
//! it, and masking would hide it.
//!
//! The reader follows EMU00 4.7: reads come in order, each once; an
//! empty window refuses with [`TAPE_READER_EMPTY`] while the host may
//! still feed (a refill, not EOF); once the host [`seal`](TapeReader::seal)s
//! the tape and the window drains, reads refuse with
//! [`TAPE_END_OF_DATA`] and the state no longer advances. Feeding after
//! the seal refuses with the same code. The punch follows the same
//! section: a write past capacity refuses with [`TAPE_PUNCH_FULL`] and
//! changes nothing.
//!
//! Everything is by value and every operation is total. Refusal codes
//! live beside the console's (`0xF0` bad offset, `0xF1`/`0xF2` taken):
//! `0xF3`..`0xF9` here, `0xFF` stays the bus's out-of-band marker.
//!
//! Class C (like `emu-core`, EMU00 3.3): no `unsafe`, no loops except
//! `for i in 0..K`, no division or remainder, no panic path, shifts by
//! literal amounts only, no heap types, no floats.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::arithmetic_side_effects)]

use emu_core::{Device, UnitReply, UnitReq, Width};

/// Tape window capacity in frames: one short strip before the host must
/// feed (reader) or drain (punch).
pub const TAPE_FRAME_BYTES: usize = 64;

/// Largest 5-hole row value. Anything wider is refused, never masked.
pub const TAPE_ROW_MAX: u8 = 31;

/// Refusal code: the reader window is empty but unsealed; the host may
/// still feed. A refill, not EOF.
pub const TAPE_READER_EMPTY: u8 = 0xF3;
/// Refusal code: the tape is sealed and drained; no read will ever
/// succeed again.
pub const TAPE_END_OF_DATA: u8 = 0xF4;
/// Refusal code: the punch window is full; the host must drain. The
/// state is unchanged.
pub const TAPE_PUNCH_FULL: u8 = 0xF5;
/// Refusal code: a frame value above [`TAPE_ROW_MAX`]. The state is
/// unchanged.
pub const TAPE_BAD_FRAME: u8 = 0xF6;
/// Refusal code: a guest store to the reader. The reader is read-only;
/// the host feeds it with [`TapeReader::feed`].
pub const TAPE_READ_ONLY: u8 = 0xF7;
/// Refusal code: a guest load from the punch. The punch is write-only;
/// the host drains it with [`TapePunch::drain`].
pub const TAPE_WRITE_ONLY: u8 = 0xF8;
/// Refusal code: a host feed to a full reader window; the board must
/// read first. The state is unchanged.
pub const TAPE_READER_FULL: u8 = 0xF9;

// ---------------------------------------------------------------------------
// Reader
// ---------------------------------------------------------------------------

/// Reader state. Fields are private: only [`TapeReader`] makes or
/// changes them (VOS02 rule 2, via the trait), plus [`TapeReader::feed`]
/// and [`TapeReader::seal`] for the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TapeReaderState {
    frames: [u8; TAPE_FRAME_BYTES],
    head: u16,
    len: u16,
    sealed: bool,
}

/// 5-hole paper-tape reader. Single port at offset zero; declares only
/// the byte width, so wider bus requests fail closed as
/// `WidthUnsupported` instead of splitting a row across accesses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TapeReader;

impl Device for TapeReader {
    type State = TapeReaderState;

    fn size() -> u64 {
        1
    }

    fn init() -> TapeReaderState {
        TapeReaderState {
            frames: [0; TAPE_FRAME_BYTES],
            head: 0,
            len: 0,
            sealed: false,
        }
    }

    fn supports_width(width: Width) -> bool {
        width.units() == 1
    }

    fn access(state: TapeReaderState, req: UnitReq, _tick: u64) -> (UnitReply, TapeReaderState) {
        if req.offset() != 0 {
            return (UnitReply::new(0, false, Some(0xF0)), state);
        }
        match req.put() {
            Some(_) => (UnitReply::new(0, false, Some(TAPE_READ_ONLY)), state),
            None => TapeReader::read(state),
        }
    }
}

impl TapeReader {
    /// Frames waiting in the window.
    pub const fn window_len(state: TapeReaderState) -> u16 {
        state.len
    }

    /// Whether the host has sealed the tape (no more frames coming).
    pub const fn is_sealed(state: TapeReaderState) -> bool {
        state.sealed
    }

    /// Read one frame: the oldest unread row, or a refusal. An empty
    /// unsealed window refuses with [`TAPE_READER_EMPTY`] (feed more);
    /// an empty sealed window refuses with [`TAPE_END_OF_DATA`] and the
    /// state does not advance (EMU00 `tape_eof`).
    fn read(state: TapeReaderState) -> (UnitReply, TapeReaderState) {
        if state.len == 0 {
            let code = if state.sealed {
                TAPE_END_OF_DATA
            } else {
                TAPE_READER_EMPTY
            };
            return (UnitReply::new(0, false, Some(code)), state);
        }
        let mut data: u8 = 0;
        let mut frames = state.frames;
        // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
        #[allow(clippy::needless_range_loop)]
        for i in 0..TAPE_FRAME_BYTES {
            if i as u16 == state.head {
                data = frames[i];
                frames[i] = 0;
            }
        }
        // Wraps without remainder: the head is below the size, so one
        // increment stays in `u16` and one comparison folds it back.
        let head = if state.head.saturating_add(1) >= TAPE_FRAME_BYTES as u16 {
            0
        } else {
            state.head.saturating_add(1)
        };
        (
            UnitReply::new(data, false, None),
            TapeReaderState {
                frames,
                head,
                len: state.len.saturating_sub(1),
                ..state
            },
        )
    }

    /// Feed one host frame into the window. Returns the next state and
    /// the refusal code, or `None` when admitted. Range is checked
    /// first (malformed input is refused in every state), then the
    /// seal, then capacity.
    pub fn feed(state: TapeReaderState, frame: u8) -> (TapeReaderState, Option<u8>) {
        if frame > TAPE_ROW_MAX {
            return (state, Some(TAPE_BAD_FRAME));
        }
        if state.sealed {
            return (state, Some(TAPE_END_OF_DATA));
        }
        if state.len as usize >= TAPE_FRAME_BYTES {
            return (state, Some(TAPE_READER_FULL));
        }
        let mut frames = state.frames;
        // The tail is below twice the size (head and length each are),
        // so one comparison folds it back without remainder.
        let tail = state.head.saturating_add(state.len);
        let at = if tail >= TAPE_FRAME_BYTES as u16 {
            tail.saturating_sub(TAPE_FRAME_BYTES as u16)
        } else {
            tail
        } as usize;
        // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
        #[allow(clippy::needless_range_loop)]
        for i in 0..TAPE_FRAME_BYTES {
            if i == at {
                frames[i] = frame;
            }
        }
        (
            TapeReaderState {
                frames,
                len: state.len.saturating_add(1),
                ..state
            },
            None,
        )
    }

    /// Seal the tape: no more frames are coming. Idempotent; sealing an
    /// empty window makes the next read end-of-data.
    pub const fn seal(state: TapeReaderState) -> TapeReaderState {
        TapeReaderState {
            sealed: true,
            ..state
        }
    }
}

// ---------------------------------------------------------------------------
// Punch
// ---------------------------------------------------------------------------

/// Punch state. Fields are private: only [`TapePunch`] makes or changes
/// them (VOS02 rule 2, via the trait), plus [`TapePunch::drain`] for
/// the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TapePunchState {
    frames: [u8; TAPE_FRAME_BYTES],
    head: u16,
    len: u16,
}

/// 5-hole paper-tape punch. Single port at offset zero; declares only
/// the byte width, so wider bus requests fail closed as
/// `WidthUnsupported` instead of splitting a row across accesses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TapePunch;

impl Device for TapePunch {
    type State = TapePunchState;

    fn size() -> u64 {
        1
    }

    fn init() -> TapePunchState {
        TapePunchState {
            frames: [0; TAPE_FRAME_BYTES],
            head: 0,
            len: 0,
        }
    }

    fn supports_width(width: Width) -> bool {
        width.units() == 1
    }

    fn access(state: TapePunchState, req: UnitReq, _tick: u64) -> (UnitReply, TapePunchState) {
        if req.offset() != 0 {
            return (UnitReply::new(0, false, Some(0xF0)), state);
        }
        match req.put() {
            Some(v) => TapePunch::store(state, v),
            None => (UnitReply::new(0, false, Some(TAPE_WRITE_ONLY)), state),
        }
    }
}

impl TapePunch {
    /// Frames waiting in the window.
    pub const fn window_len(state: TapePunchState) -> u16 {
        state.len
    }

    /// Store one frame: append to the window, or refuse. A value above
    /// [`TAPE_ROW_MAX`] refuses with [`TAPE_BAD_FRAME`]; a full window
    /// refuses with [`TAPE_PUNCH_FULL`]. Either way the state is
    /// unchanged: a refusal is backpressure, never silent loss (EMU00
    /// `tape_full`).
    fn store(state: TapePunchState, frame: u8) -> (UnitReply, TapePunchState) {
        if frame > TAPE_ROW_MAX {
            return (UnitReply::new(0, false, Some(TAPE_BAD_FRAME)), state);
        }
        if state.len as usize >= TAPE_FRAME_BYTES {
            return (UnitReply::new(0, false, Some(TAPE_PUNCH_FULL)), state);
        }
        let mut frames = state.frames;
        // The tail is below twice the size (head and length each are),
        // so one comparison folds it back without remainder.
        let tail = state.head.saturating_add(state.len);
        let at = if tail >= TAPE_FRAME_BYTES as u16 {
            tail.saturating_sub(TAPE_FRAME_BYTES as u16)
        } else {
            tail
        } as usize;
        // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
        #[allow(clippy::needless_range_loop)]
        for i in 0..TAPE_FRAME_BYTES {
            if i == at {
                frames[i] = frame;
            }
        }
        (
            UnitReply::new(frame, false, None),
            TapePunchState {
                frames,
                len: state.len.saturating_add(1),
                ..state
            },
        )
    }

    /// Drain one punched frame for the host: the oldest unwritten row,
    /// or `None` when the window is empty (the host polls; emptiness is
    /// not an error).
    pub fn drain(state: TapePunchState) -> (Option<u8>, TapePunchState) {
        if state.len == 0 {
            return (None, state);
        }
        let mut data: u8 = 0;
        let mut frames = state.frames;
        // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
        #[allow(clippy::needless_range_loop)]
        for i in 0..TAPE_FRAME_BYTES {
            if i as u16 == state.head {
                data = frames[i];
                frames[i] = 0;
            }
        }
        // Wraps without remainder: the head is below the size, so one
        // increment stays in `u16` and one comparison folds it back.
        let head = if state.head.saturating_add(1) >= TAPE_FRAME_BYTES as u16 {
            0
        } else {
            state.head.saturating_add(1)
        };
        (
            Some(data),
            TapePunchState {
                frames,
                head,
                len: state.len.saturating_sub(1),
            },
        )
    }
}
