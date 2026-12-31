//! # load-orders: rung-local EDSAC orders (VOS-C18, VOS-007 loader)
//!
//! A streaming [`load::Loader`] for the EDSAC rung's initial-orders-style
//! tape. The 5-hole reader yields 5-bit rows; every input byte carries
//! one row in its low 5 bits (high bits set reject the byte — the
//! reader cannot punch them). Rows accumulate little-endian into fields
//! of at most 4 rows (20 bits); addresses and lengths are 18-bit
//! (EDSAC word range), so a field whose top two bits are set is
//! malformed and rejected.
//!
//! ```text
//! rows    meaning
//! 2       magic 0x0E, 0x0A (rung-local; no historical claim)
//! then orders, one opcode row each:
//! 0x01    SEG: 4 rows base (18-bit) + 4 rows length in bytes (18-bit)
//! 0x02    DATA: 4 rows count N (18-bit) + 2N rows of N bytes
//! 0x03    ENTRY: 4 rows address (18-bit)
//! ```
//!
//! A DATA byte lands at the running address, which starts at the last
//! SEG base and must stay inside that segment: a DATA order with no
//! prior SEG, or a run longer than the segment's remainder, rejects.
//! Anything else malformed — bad magic, high bits set, unknown opcode,
//! a 19-plus-bit field value, a trailing row after ENTRY — reports
//! [`load::LoadOutcome::Reject`] with [`REJECT_CODE`], sticky per the
//! contract. Like the other decoders, this loader delivers bytes; the
//! rung board packs them into EDSAC words.
//!
//! A stream that simply ends is *incomplete*, not malformed: the composer
//! notices the missing [`load::LoadOutcome::Entry`].
//!
//! Class **C** (EMU00 3.3): fixed state, total steps, literal shifts
//! only, no `unsafe`, no heap, no floats.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::arithmetic_side_effects)]

use load::{LoadOutcome, LoadSeg, Loader};

/// Refusal code: the tape is not rung-local EDSAC orders.
pub const REJECT_CODE: u8 = 0x01;

/// Magic rows (rung-local constant).
const MAGIC_0: u8 = 0x0E;
const MAGIC_1: u8 = 0x0A;

/// Opcodes (one 5-bit row each).
const OP_SEG: u8 = 0x01;
const OP_DATA: u8 = 0x02;
const OP_ENTRY: u8 = 0x03;

/// Rows per 18-bit field.
const FIELD_ROWS: u8 = 4;
/// Rows per data byte (10 bits, top two must be zero).
const BYTE_ROWS: u8 = 2;
/// 18-bit ceiling: field values must be below this.
const WORD_MAX: u32 = 1 << 18;

/// Parser phases.
const PH_MAGIC: u8 = 0;
const PH_ORDER: u8 = 1;
const PH_SEG_BASE: u8 = 2;
const PH_SEG_LEN: u8 = 3;
const PH_DATA_COUNT: u8 = 4;
const PH_DATA_BYTES: u8 = 5;
const PH_ENTRY: u8 = 6;
const PH_DONE: u8 = 7;

/// Parser state. Fixed size, `Copy`, no heap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrdersState {
    phase: u8,
    /// Rows per field (4 for 18-bit fields, 2 for data bytes).
    flen: u8,
    /// Rows still missing in the current field.
    remaining: u8,
    /// Field accumulator.
    acc: u32,
    /// Magic rows matched so far.
    magic: u8,
    base: u32,
    /// Running address and bytes left in the current segment.
    at: u32,
    left: u32,
    /// Data bytes still missing in the current run.
    count: u32,
    rejected: bool,
}

/// The orders decoder (namespace struct; state is [`OrdersState`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrdersLoader;

impl Loader for OrdersLoader {
    type State = OrdersState;

    const REJECT_CODE: u8 = REJECT_CODE;

    fn init() -> OrdersState {
        OrdersState {
            phase: PH_MAGIC,
            flen: 1,
            remaining: 2,
            acc: 0,
            magic: 0,
            base: 0,
            at: 0,
            left: 0,
            count: 0,
            rejected: false,
        }
    }

    fn step(state: OrdersState, byte: u8) -> (OrdersState, LoadOutcome) {
        if state.rejected {
            return (state, LoadOutcome::Reject(Self::REJECT_CODE));
        }
        // The reader yields 5-bit rows; high bits fail closed.
        if byte & 0xE0 != 0 {
            return reject(state);
        }
        let row = byte & 0x1F;
        match state.phase {
            PH_MAGIC => step_magic(state, row),
            PH_ORDER => step_order(state, row),
            PH_DONE => reject(state),
            PH_SEG_BASE | PH_SEG_LEN | PH_DATA_COUNT | PH_DATA_BYTES | PH_ENTRY => {
                step_field(state, row)
            }
            // Unreachable: only phases 0-7 are ever entered. A hostile
            // phase fails closed instead of decoding as a field.
            _ => reject(state),
        }
    }
}

/// Latch rejection.
fn reject(state: OrdersState) -> (OrdersState, LoadOutcome) {
    (
        OrdersState {
            rejected: true,
            ..state
        },
        LoadOutcome::Reject(OrdersLoader::REJECT_CODE),
    )
}

/// Fold one 5-bit row into the field accumulator. Shifts are literal
/// per arm (SH9): 0, 5, 10 or 15 by rows remaining.
fn feed(state: OrdersState, row: u8) -> (u32, bool) {
    let part: u32 = match (state.flen, state.remaining) {
        (4, 4) | (2, 2) => row as u32,
        (4, 3) | (2, 1) => (row as u32) << 5,
        (4, 2) => (row as u32) << 10,
        (4, 1) => (row as u32) << 15,
        // Unreachable: callers set flen 2/4 with 1 <= remaining <= flen.
        _ => 0,
    };
    (state.acc | part, state.remaining <= 1)
}

/// Advance within a field. Only runs while `remaining > 1`.
fn fed(state: OrdersState, acc: u32) -> OrdersState {
    OrdersState {
        acc,
        remaining: state.remaining.saturating_sub(1),
        ..state
    }
}

fn step_magic(state: OrdersState, row: u8) -> (OrdersState, LoadOutcome) {
    let want = if state.magic == 0 { MAGIC_0 } else { MAGIC_1 };
    if row != want {
        return reject(state);
    }
    if state.magic >= 1 {
        (
            OrdersState {
                phase: PH_ORDER,
                ..state
            },
            LoadOutcome::More,
        )
    } else {
        (OrdersState { magic: 1, ..state }, LoadOutcome::More)
    }
}

fn step_order(state: OrdersState, row: u8) -> (OrdersState, LoadOutcome) {
    match row {
        OP_SEG => (
            OrdersState {
                phase: PH_SEG_BASE,
                flen: FIELD_ROWS,
                remaining: FIELD_ROWS,
                acc: 0,
                ..state
            },
            LoadOutcome::More,
        ),
        OP_DATA => (
            OrdersState {
                phase: PH_DATA_COUNT,
                flen: FIELD_ROWS,
                remaining: FIELD_ROWS,
                acc: 0,
                ..state
            },
            LoadOutcome::More,
        ),
        OP_ENTRY => (
            OrdersState {
                phase: PH_ENTRY,
                flen: FIELD_ROWS,
                remaining: FIELD_ROWS,
                acc: 0,
                ..state
            },
            LoadOutcome::More,
        ),
        _ => reject(state),
    }
}

/// A field completed: validate the 18-bit ceiling and dispatch.
fn step_field(state: OrdersState, row: u8) -> (OrdersState, LoadOutcome) {
    let (acc, done) = feed(state, row);
    if !done {
        return (fed(state, acc), LoadOutcome::More);
    }
    match state.phase {
        PH_SEG_BASE => {
            if acc >= WORD_MAX {
                return reject(state);
            }
            (
                OrdersState {
                    phase: PH_SEG_LEN,
                    flen: FIELD_ROWS,
                    remaining: FIELD_ROWS,
                    acc: 0,
                    base: acc,
                    ..state
                },
                LoadOutcome::More,
            )
        }
        PH_SEG_LEN => {
            if acc >= WORD_MAX {
                return reject(state);
            }
            // EDSAC addresses are 18 bits: the segment must end inside
            // the word space. Both arms are reachable (see the
            // word-space test): base and len are below 2^18, so the
            // saturating add is the exact sum and `new` cannot overflow.
            let end = state.base.saturating_add(acc);
            if end > WORD_MAX {
                return reject(state);
            }
            (
                OrdersState {
                    phase: PH_ORDER,
                    flen: 1,
                    remaining: 1,
                    at: state.base,
                    left: acc,
                    ..state
                },
                LoadOutcome::Seg(LoadSeg::new(state.base, acc)),
            )
        }
        PH_DATA_COUNT => {
            if acc >= WORD_MAX {
                return reject(state);
            }
            // An empty run announces nothing: straight back to orders.
            if acc == 0 {
                return (
                    OrdersState {
                        phase: PH_ORDER,
                        flen: 1,
                        remaining: 1,
                        ..state
                    },
                    LoadOutcome::More,
                );
            }
            (
                OrdersState {
                    phase: PH_DATA_BYTES,
                    flen: BYTE_ROWS,
                    remaining: BYTE_ROWS,
                    acc: 0,
                    count: acc,
                    ..state
                },
                LoadOutcome::More,
            )
        }
        // Empty runs skip this phase, so count is positive on entry
        // and returns to ORDER at zero; the saturating decrement below
        // keeps even a hostile zero total.
        PH_DATA_BYTES => step_data_byte(state, acc),
        _ => {
            if acc >= WORD_MAX {
                return reject(state);
            }
            (
                OrdersState {
                    phase: PH_DONE,
                    ..state
                },
                LoadOutcome::Entry(acc),
            )
        }
    }
}

/// One data byte: must land inside the current segment's remainder.
fn step_data_byte(state: OrdersState, byte: u32) -> (OrdersState, LoadOutcome) {
    if byte >= 256 {
        return reject(state);
    }
    match state.left.checked_sub(1) {
        Some(remaining) => {
            let addr = state.at;
            let next = OrdersState {
                at: state.at.saturating_add(1),
                left: remaining,
                count: state.count.saturating_sub(1),
                flen: BYTE_ROWS,
                remaining: BYTE_ROWS,
                acc: 0,
                ..state
            };
            let next = if next.count == 0 {
                OrdersState {
                    phase: PH_ORDER,
                    flen: 1,
                    remaining: 1,
                    ..next
                }
            } else {
                next
            };
            (
                next,
                LoadOutcome::Data {
                    addr,
                    byte: byte as u8,
                },
            )
        }
        // No segment remainder: a DATA run longer than its segment, or
        // a run with no SEG at all, fails closed.
        None => reject(state),
    }
}
