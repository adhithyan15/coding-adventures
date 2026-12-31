//! # emu-dev-console: the VOS console device (VOS-006a, EMU00)
//!
//! A byte UART data port as an [`emu_core::Device`]: guest stores append
//! to a fixed output FIFO the board drains, guest loads pop from a fixed
//! input FIFO the host feeds. Everything is by value and every operation
//! is total: a full output refuses with [`CONSOLE_OUT_FULL`], an empty
//! input refuses with [`CONSOLE_IN_EMPTY`], and any non-zero offset
//! refuses with `0xF0` like [`emu_core::RamDevice`].
//!
//! Class C (like `emu-core`, EMU00 3.3): no `unsafe`, no loops except
//! `for i in 0..K`, no division or remainder, no panic path, shifts by
//! literal amounts only, no heap types, no floats.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::arithmetic_side_effects)]

use emu_core::{Device, UnitReply, UnitReq, Width};

/// Output FIFO capacity in bytes: one short screen of evidence before
/// the board must drain.
pub const CONSOLE_OUT_BYTES: usize = 256;
/// Input FIFO capacity in bytes: one line of host keystrokes.
pub const CONSOLE_IN_BYTES: usize = 64;

/// Refusal code: the output FIFO is full; the board must drain.
pub const CONSOLE_OUT_FULL: u8 = 0xF1;
/// Refusal code: the input FIFO is empty; the host has fed nothing.
pub const CONSOLE_IN_EMPTY: u8 = 0xF2;

/// Console state. Fields are private: only `ConsoleDevice` makes or
/// changes it (VOS02 rule 2, via the trait), plus [`ConsoleDevice::feed`]
/// for the host and [`ConsoleDevice::drain`] for the board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsoleState {
    out: [u8; CONSOLE_OUT_BYTES],
    out_len: u16,
    input: [u8; CONSOLE_IN_BYTES],
    in_head: u16,
    in_len: u16,
}

/// Byte UART data port. Single port at offset zero; declares only the
/// byte width, so wider bus requests fail closed as `WidthUnsupported`
/// instead of splitting a character across accesses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsoleDevice;

impl Device for ConsoleDevice {
    type State = ConsoleState;

    fn size() -> u64 {
        1
    }

    fn init() -> ConsoleState {
        ConsoleState {
            out: [0; CONSOLE_OUT_BYTES],
            out_len: 0,
            input: [0; CONSOLE_IN_BYTES],
            in_head: 0,
            in_len: 0,
        }
    }

    fn supports_width(width: Width) -> bool {
        width.units() == 1
    }

    fn access(state: ConsoleState, req: UnitReq, _tick: u64) -> (UnitReply, ConsoleState) {
        if req.offset() != 0 {
            return (UnitReply::new(0, false, Some(0xF0)), state);
        }
        match req.put() {
            Some(b) => ConsoleDevice::store(state, b),
            None => ConsoleDevice::load(state),
        }
    }
}

impl ConsoleDevice {
    /// Bytes currently waiting in the output FIFO.
    pub const fn output_len(state: ConsoleState) -> u16 {
        state.out_len
    }

    /// Bytes currently waiting in the input FIFO.
    pub const fn input_len(state: ConsoleState) -> u16 {
        state.in_len
    }

    /// Store one byte: append to the output FIFO, or refuse when full.
    /// The caller still owns draining: a refusal is backpressure, never
    /// silent loss.
    fn store(state: ConsoleState, b: u8) -> (UnitReply, ConsoleState) {
        if state.out_len as usize >= CONSOLE_OUT_BYTES {
            return (UnitReply::new(0, false, Some(CONSOLE_OUT_FULL)), state);
        }
        let mut out = state.out;
        // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
        #[allow(clippy::needless_range_loop)]
        for i in 0..CONSOLE_OUT_BYTES {
            if i as u16 == state.out_len {
                out[i] = b;
            }
        }
        (
            UnitReply::new(b, false, None),
            ConsoleState {
                out,
                out_len: state.out_len.saturating_add(1),
                ..state
            },
        )
    }

    /// Load one byte: pop the oldest input, or refuse when empty. A guest
    /// that needs polling learns it from the refusal, not from a zero
    /// that could also be a typed NUL. `in_head` stays below the FIFO
    /// size by construction (private field, wrapped on every pop), so
    /// the scan always meets exactly one slot.
    fn load(state: ConsoleState) -> (UnitReply, ConsoleState) {
        if state.in_len == 0 {
            return (UnitReply::new(0, false, Some(CONSOLE_IN_EMPTY)), state);
        }
        let mut data: u8 = 0;
        let mut input = state.input;
        // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
        #[allow(clippy::needless_range_loop)]
        for i in 0..CONSOLE_IN_BYTES {
            if i as u16 == state.in_head {
                data = input[i];
                input[i] = 0;
            }
        }
        // Wraps without remainder: the head is below the size, so one
        // increment stays in `u16` and one comparison folds it back.
        let in_head = if state.in_head.saturating_add(1) >= CONSOLE_IN_BYTES as u16 {
            0
        } else {
            state.in_head.saturating_add(1)
        };
        (
            UnitReply::new(data, false, None),
            ConsoleState {
                input,
                in_head,
                in_len: state.in_len.saturating_sub(1),
                ..state
            },
        )
    }

    /// Feed one host byte into the input FIFO. Returns the next state and
    /// whether the byte was admitted: a full FIFO keeps the state and
    /// reports `false` (the host retries after the guest reads).
    pub fn feed(state: ConsoleState, b: u8) -> (ConsoleState, bool) {
        if state.in_len as usize >= CONSOLE_IN_BYTES {
            return (state, false);
        }
        let mut input = state.input;
        // The tail is below twice the size (head and length each are),
        // so one comparison folds it back without remainder.
        let tail = state.in_head.saturating_add(state.in_len);
        let at = if tail >= CONSOLE_IN_BYTES as u16 {
            tail.saturating_sub(CONSOLE_IN_BYTES as u16)
        } else {
            tail
        } as usize;
        // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
        #[allow(clippy::needless_range_loop)]
        for i in 0..CONSOLE_IN_BYTES {
            if i == at {
                input[i] = b;
            }
        }
        (
            ConsoleState {
                input,
                in_len: state.in_len.saturating_add(1),
                ..state
            },
            true,
        )
    }

    /// Drain the output FIFO for the board: the bytes written so far and
    /// their count, with the state cleared behind them.
    pub fn drain(state: ConsoleState) -> ([u8; CONSOLE_OUT_BYTES], u16, ConsoleState) {
        (
            state.out,
            state.out_len,
            ConsoleState {
                out: [0; CONSOLE_OUT_BYTES],
                out_len: 0,
                ..state
            },
        )
    }
}
