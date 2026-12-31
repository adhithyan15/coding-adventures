//! # load-flat: the flat image decoder (VOS-C18, implementation `i`)
//!
//! The simplest [`load::Loader`]: one declared segment, raw bytes, one
//! entry address. Byte layout, little-endian throughout:
//!
//! ```text
//! offset  size  meaning
//! 0       2     magic `FL` (0x46 0x4C)
//! 2       4     segment base
//! 6       4     segment length in bytes
//! 10      len   image bytes → Data{base + i}
//! 10+len  4     entry address → Entry
//! ```
//!
//! Anything else — bad magic, a base/length pair whose end overflows
//! `u32` (see [`load::LoadSeg::try_new`]), a byte after the entry —
//! reports [`load::LoadOutcome::Reject`] with [`REJECT_CODE`], sticky
//! per the contract. A stream that simply ends is *incomplete*, not
//! malformed: the composer notices the missing [`load::LoadOutcome::Entry`].
//!
//! Class **C** (EMU00 3.3): fixed state, total steps, literal shifts
//! only, no `unsafe`, no heap, no floats.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::arithmetic_side_effects)]

use load::{LoadOutcome, LoadSeg, Loader};

/// Refusal code for every `load-flat` rejection: the format has one
/// malformed class (bad magic, overflowing segment, trailing bytes).
pub const REJECT_CODE: u8 = 0x01;

/// Parser state. Fixed 19 bytes, `Copy`, no heap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlatState {
    phase: u8,
    idx: u8,
    acc: u32,
    base: u32,
    left: u32,
    at: u32,
    rejected: bool,
}

/// Phases of the header/data/entry walk.
const PH_MAGIC_0: u8 = 0;
const PH_MAGIC_1: u8 = 1;
const PH_BASE: u8 = 2;
const PH_LEN: u8 = 3;
const PH_DATA: u8 = 4;
const PH_ENTRY: u8 = 5;
const PH_DONE: u8 = 6;

/// The flat image decoder (namespace struct; state is [`FlatState`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlatLoader;

impl Loader for FlatLoader {
    type State = FlatState;

    const REJECT_CODE: u8 = REJECT_CODE;

    fn init() -> FlatState {
        FlatState {
            phase: PH_MAGIC_0,
            idx: 0,
            acc: 0,
            base: 0,
            left: 0,
            at: 0,
            rejected: false,
        }
    }

    fn step(state: FlatState, byte: u8) -> (FlatState, LoadOutcome) {
        if state.rejected {
            return (state, LoadOutcome::Reject(Self::REJECT_CODE));
        }
        match state.phase {
            PH_MAGIC_0 => {
                if byte == 0x46 {
                    (
                        FlatState {
                            phase: PH_MAGIC_1,
                            ..state
                        },
                        LoadOutcome::More,
                    )
                } else {
                    reject(state)
                }
            }
            PH_MAGIC_1 => {
                if byte == 0x4C {
                    (
                        FlatState {
                            phase: PH_BASE,
                            idx: 0,
                            acc: 0,
                            ..state
                        },
                        LoadOutcome::More,
                    )
                } else {
                    reject(state)
                }
            }
            PH_BASE => {
                let (base, done) = feed_le(state, byte);
                if done {
                    (
                        FlatState {
                            phase: PH_LEN,
                            idx: 0,
                            acc: 0,
                            base,
                            ..state
                        },
                        LoadOutcome::More,
                    )
                } else {
                    let advanced = bumped(state);
                    (
                        FlatState {
                            acc: base,
                            ..advanced
                        },
                        LoadOutcome::More,
                    )
                }
            }
            PH_LEN => {
                let (len, done) = feed_le(state, byte);
                if done {
                    match LoadSeg::try_new(state.base, len) {
                        Some(seg) => (
                            FlatState {
                                phase: PH_DATA,
                                left: len,
                                at: state.base,
                                ..state
                            },
                            LoadOutcome::Seg(seg),
                        ),
                        None => reject(state),
                    }
                } else {
                    let advanced = bumped(state);
                    (
                        FlatState {
                            acc: len,
                            ..advanced
                        },
                        LoadOutcome::More,
                    )
                }
            }
            PH_DATA => {
                match state.left.checked_sub(1) {
                    // `at` stays below `base + len <= u32::MAX` (the
                    // segment was admitted by `try_new`), so the
                    // saturating add is the identity on every reachable
                    // state — and total even on a hostile one.
                    Some(remaining) => {
                        let next = state.at.saturating_add(1);
                        (
                            FlatState {
                                left: remaining,
                                at: next,
                                ..state
                            },
                            LoadOutcome::Data {
                                addr: state.at,
                                byte,
                            },
                        )
                    }
                    // No data left (including zero-length segments): this
                    // byte is already the first entry byte, not a silent
                    // transition — swallowing it would shift the entry
                    // window and lose `Entry` forever.
                    None => step_entry(
                        FlatState {
                            phase: PH_ENTRY,
                            idx: 0,
                            acc: 0,
                            ..state
                        },
                        byte,
                    ),
                }
            }
            PH_ENTRY => step_entry(state, byte),
            _ => reject(state),
        }
    }
}

/// Advance the field index. Only runs while `idx < 4` (completion
/// resets it), so the saturating add is the identity on every reachable
/// state — and total even on a hostile one.
fn bumped(state: FlatState) -> FlatState {
    FlatState {
        idx: state.idx.saturating_add(1),
        ..state
    }
}

/// Fold one entry byte. Shared by the entry phase and the data→entry
/// handoff so the first entry byte is never swallowed.
fn step_entry(state: FlatState, byte: u8) -> (FlatState, LoadOutcome) {
    let (entry, done) = feed_le(state, byte);
    if done {
        (
            FlatState {
                phase: PH_DONE,
                ..state
            },
            LoadOutcome::Entry(entry),
        )
    } else {
        let advanced = bumped(state);
        (
            FlatState {
                acc: entry,
                ..advanced
            },
            LoadOutcome::More,
        )
    }
}

/// Latch rejection.
fn reject(state: FlatState) -> (FlatState, LoadOutcome) {
    (
        FlatState {
            rejected: true,
            ..state
        },
        LoadOutcome::Reject(FlatLoader::REJECT_CODE),
    )
}

/// Fold one little-endian byte into the accumulator: returns the new
/// value and whether four bytes are complete. Shifts are literal per
/// arm (SH9); the `idx + 1` only runs while `idx < 4`, so it cannot
/// overflow — but `checked_add` states that instead of asserting it.
fn feed_le(state: FlatState, byte: u8) -> (u32, bool) {
    let part: u32 = match state.idx {
        0 => byte as u32,
        1 => (byte as u32) << 8,
        2 => (byte as u32) << 16,
        _ => (byte as u32) << 24,
    };
    let acc = state.acc | part;
    // `idx` never exceeds 3 on a reachable state (completion advances
    // the phase and resets it), so saturation is the identity here —
    // and the fold stays total even on a hostile state.
    (acc, state.idx.saturating_add(1) >= 4)
}
