//! # load: the VOS streaming image-decoder contract (VOS-C18)
//!
//! A pool interface (VOS04 section 2): `step(state, byte)` classifies one
//! input byte into [`LoadOutcome`] — [`LoadOutcome::More`] (need more
//! bytes), [`LoadOutcome::Seg`] (a segment declared), [`LoadOutcome::Data`]
//! (one byte at an address), [`LoadOutcome::Entry`] (the entry address),
//! or [`LoadOutcome::Reject`] (malformed input, with a refusal code).
//! Formats (`load-flat`, `load-elf32`, rung-local EDSAC orders) implement
//! [`Loader`]; the fuzz corpus of VOS04 section 5.2 line 8 exercises them.
//!
//! ## Rules every implementation follows
//!
//! * **Control/data split** (VOS04 decision 1.3): `step` never stores.
//!   A [`LoadOutcome::Data`] outcome carries its address, and that address
//!   always lies inside an already-declared segment — check it with
//!   [`LoadSeg::contains`]. Storing is the composer's job.
//! * **Reject is sticky**: once `step` returns [`LoadOutcome::Reject`],
//!   every later `step` on that state returns [`LoadOutcome::Reject`]
//!   (same code) until `init`. A corrupt stream never resurrects.
//! * **Bounded steps**: `step` is O(1) in the input — fixed loops only,
//!   no searching, no allocation. Class **C** (like `emu-core`, EMU00
//!   3.3): no `unsafe`, no loops except `for i in 0..K`, no division or
//!   remainder, no panic path, shifts by literal amounts only, no heap
//!   types, no floats.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::arithmetic_side_effects)]

/// A declared segment: image bytes may land at `base .. base + len`.
/// Fields are private with getters (VOS02 rule 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadSeg {
    base: u32,
    len: u32,
}

impl LoadSeg {
    /// Declare the half-open byte range `base .. base + len`.
    ///
    /// Well-formedness requires [`LoadSeg::end`] to be `Some`: a
    /// segment whose end overflows `u32` is malformed and must be
    /// rejected (see [`LoadSeg::try_new`]), never wrapped. A composer
    /// must check `end` before relying on [`LoadSeg::contains`] alone.
    pub const fn new(base: u32, len: u32) -> LoadSeg {
        LoadSeg { base, len }
    }

    /// Checked declare: `None` when `base + len` overflows `u32`,
    /// so a malformed segment never reaches [`LoadSeg::contains`].
    pub const fn try_new(base: u32, len: u32) -> Option<LoadSeg> {
        match base.checked_add(len) {
            Some(_) => Some(LoadSeg { base, len }),
            None => None,
        }
    }

    /// The first address of the segment.
    pub const fn base(self) -> u32 {
        self.base
    }

    /// The segment length in bytes.
    pub const fn len(self) -> u32 {
        self.len
    }

    /// Whether the segment is empty (contains no address).
    pub const fn is_empty(self) -> bool {
        self.len == 0
    }

    /// One past the last address. `None` on overflow — a segment whose
    /// end does not fit `u32` is malformed and must be rejected, never
    /// wrapped.
    pub const fn end(self) -> Option<u32> {
        self.base.checked_add(self.len)
    }

    /// Whether `addr` lies inside the segment. Overflow-free: the
    /// checked subtraction misses (instead of wrapping) below the base,
    /// and an empty segment contains nothing.
    ///
    /// Callers must only pass well-formed segments ([`LoadSeg::end`]
    /// is `Some` — see [`LoadSeg::try_new`]): on a malformed segment
    /// `contains` stays mathematically correct but admits bytes under a
    /// range no memory map can hold.
    pub const fn contains(self, addr: u32) -> bool {
        if self.is_empty() {
            return false;
        }
        match addr.checked_sub(self.base) {
            Some(d) => d < self.len,
            None => false,
        }
    }

    /// Whether `other` lies wholly inside `self`: both ends ordered and
    /// the end computable. A composer uses this to admit a declared
    /// segment into a memory map without re-deriving the arithmetic.
    pub const fn covers(self, other: LoadSeg) -> bool {
        if !self.contains(other.base) {
            return false;
        }
        match (self.end(), other.end()) {
            (Some(a), Some(b)) => a >= b,
            _ => false,
        }
    }
}

/// What one `step` classifies. Fields are carried inline (VOS02 rule 2
/// binds state, not transient outcomes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadOutcome {
    /// Need more bytes: the byte was consumed into parser state.
    More,
    /// A segment declared. Data for it follows.
    Seg(LoadSeg),
    /// One image byte at an address inside an already-declared segment.
    Data { addr: u32, byte: u8 },
    /// The entry address. The image is complete.
    Entry(u32),
    /// Malformed input, with an implementation-defined refusal code.
    /// Sticky: later steps keep refusing until `init`.
    Reject(u8),
}

/// A structural sticky-reject envelope: wraps any [`Loader`] state and
/// short-circuits to `Reject(REJECT_CODE)` once rejected, so a buggy
/// loader cannot resurrect a corrupt stream through a generic consumer.
/// Composers that cannot audit an implementation step through this.
/// The code is normalised too: whatever code the inner loader reports,
/// the envelope reports [`Loader::REJECT_CODE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checked<S: Copy> {
    state: S,
    rejected: bool,
}

impl<S: Copy> Checked<S> {
    /// Wrap a fresh loader state.
    pub const fn new(state: S) -> Checked<S> {
        Checked {
            state,
            rejected: false,
        }
    }

    /// The wrapped loader state.
    pub const fn state(self) -> S {
        self.state
    }

    /// Whether the stream has been rejected.
    pub const fn rejected(self) -> bool {
        self.rejected
    }

    /// Step through the envelope.
    pub fn step<L>(self, byte: u8) -> (Checked<S>, LoadOutcome)
    where
        L: Loader<State = S>,
    {
        if self.rejected {
            return (self, LoadOutcome::Reject(L::REJECT_CODE));
        }
        let (next, outcome) = L::step(self.state, byte);
        match outcome {
            LoadOutcome::Reject(_) => (
                Checked {
                    state: next,
                    rejected: true,
                },
                LoadOutcome::Reject(L::REJECT_CODE),
            ),
            _ => (
                Checked {
                    state: next,
                    rejected: false,
                },
                outcome,
            ),
        }
    }
}

/// Format-agnostic conformance: from a state that just rejected, three
/// hostile bytes must all refuse with the loader's code. Every
/// [`Loader`] implementation must pass this (drive it from a rejected
/// state with `MockLoader`-style coverage in the impl crate's tests).
pub fn check_reject_sticks<L: Loader>(rejected: L::State) -> bool {
    let probes = [0x00u8, 0xFF, 0xAA];
    let mut state = rejected;
    let mut ok = true;
    // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
    #[allow(clippy::needless_range_loop)]
    for i in 0..3 {
        let (next, outcome) = L::step(state, probes[i]);
        state = next;
        if outcome != LoadOutcome::Reject(L::REJECT_CODE) {
            ok = false;
        }
    }
    ok
}

/// A streaming image decoder: total, by-value, O(1) per byte.
pub trait Loader: Sized + Copy {
    /// Parser state. Fixed size, `Copy`, no heap.
    type State: Copy;

    /// The refusal code this loader reports once its stream is corrupt.
    /// (Codes are implementation-defined; the contract pins only the
    /// `Reject(u8)` shape and the stickiness below.)
    const REJECT_CODE: u8;

    /// Fresh parser state.
    fn init() -> Self::State;

    /// Classify one byte. Total: every `(state, byte)` pair yields an
    /// outcome. After [`LoadOutcome::Reject`], every later `step` on the
    /// derived states returns [`LoadOutcome::Reject`] with
    /// [`Loader::REJECT_CODE`] until [`Loader::init`].
    fn step(state: Self::State, byte: u8) -> (Self::State, LoadOutcome);
}
