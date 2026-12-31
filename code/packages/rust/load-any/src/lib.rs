//! # load-any: every contract-legal outcome, for evidence only (VOS-C18, `a`)
//!
//! The oracle-driven loader: each step's outcome class comes from the
//! high three bits of an oracle register, and the oracle becomes the
//! raw input byte after every step (never normalized). A fuzzer feeding
//! bytes therefore explores the contract's full outcome space — every
//! [`load::LoadOutcome`] class with in-segment addresses — while every
//! emitted sequence stays contract-legal by construction:
//!
//! * the segment is fixed (`ANY_SEG = Seg{0, 16}`, implicit from
//!   [`Loader::init`]), so every [`load::LoadOutcome::Data`] address
//!   lands inside it — from the oracle's low bits (classes 2, 3) or the
//!   input's low bits (class 7);
//! * rejection latches with the one canonical code, like
//!   [`load::Checked`];
//! * entry addresses are free (the contract constrains only data).
//!
//! Like `vos-pool-any`, this is not a shippable decoder: it exists so
//! the section 5.2 fuzz target and the X3 evidence can exercise the
//! safety contract over every allowed choice.
//!
//! Class **C** (EMU00 3.3): fixed state, total steps, literal shifts
//! only, no `unsafe`, no heap, no floats.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::arithmetic_side_effects)]

use load::{LoadOutcome, LoadSeg, Loader};

/// The one segment this loader ever declares: sixteen bytes at zero.
pub const ANY_SEG: LoadSeg = LoadSeg::new(0, 16);

/// Fixed refusal code (class 6).
pub const REJECT_CODE: u8 = 0x01;

/// Parser state: two bytes. The oracle is the previous input byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnyState {
    oracle: u8,
    rejected: bool,
}

/// The oracle loader (namespace struct; state is [`AnyState`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnyLoader;

impl Loader for AnyLoader {
    type State = AnyState;

    const REJECT_CODE: u8 = REJECT_CODE;

    fn init() -> AnyState {
        AnyState {
            oracle: 0,
            rejected: false,
        }
    }

    fn step(state: AnyState, byte: u8) -> (AnyState, LoadOutcome) {
        if state.rejected {
            return (state, LoadOutcome::Reject(Self::REJECT_CODE));
        }
        let outcome = match state.oracle >> 5 {
            0 => LoadOutcome::More,
            1 => LoadOutcome::Seg(ANY_SEG),
            2 => LoadOutcome::Data {
                addr: low_addr(state.oracle),
                byte,
            },
            3 => LoadOutcome::Data {
                addr: low_addr(state.oracle),
                byte: state.oracle,
            },
            4 => LoadOutcome::Entry(low_addr(state.oracle)),
            5 => LoadOutcome::Entry(0),
            6 => LoadOutcome::Reject(Self::REJECT_CODE),
            _ => LoadOutcome::Data {
                addr: low_addr(byte),
                byte: state.oracle,
            },
        };
        match outcome {
            LoadOutcome::Reject(_) => (
                AnyState {
                    oracle: byte,
                    rejected: true,
                },
                LoadOutcome::Reject(Self::REJECT_CODE),
            ),
            _ => (
                AnyState {
                    oracle: byte,
                    rejected: false,
                },
                outcome,
            ),
        }
    }
}

/// A data/entry address inside [`ANY_SEG`]: the low four bits of the
/// oracle (classes 2–4) or of the input byte (class 7).
fn low_addr(bits: u8) -> u32 {
    (bits & 0x0F) as u32
}
