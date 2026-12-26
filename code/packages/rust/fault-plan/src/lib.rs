//! # fault-plan
//!
//! Deterministic fault scripts for test fakes
//! (spec `code/specs/DIO00-fault-plan-and-device-link.md`, part A).
//!
//! ## The idea
//!
//! A fake device, disk or link must be able to misbehave: fail a write, lose
//! power, flip a bit. If it does so at random and unrecorded, a failing test
//! cannot be run again. A [`FaultPlan`] is the one place that decides *when*
//! to misbehave. The fake asks before every operation:
//!
//! ```text
//!   fake.write(..)  ──► plan.next(Op::Write) ──► None          behave
//!                                             └► Some(effect)  misbehave like this
//! ```
//!
//! The plan does not know what an effect means; the fake interprets it (the
//! plan knows nothing about time, so "slow" is applied to the fake's own
//! clock).
//!
//! There are two sources of faults, asked in this order:
//!
//! 1. **queued** faults, written by the test: "fail the third append";
//! 2. **random** faults, drawn from a seeded generator: "one call in twenty".
//!
//! ```
//! use fault_plan::FaultPlan;
//!
//! #[derive(Clone, Copy, PartialEq)]
//! enum Op { Read, Write }
//!
//! let mut plan: FaultPlan<Op, &str> = FaultPlan::new();
//! plan.queue_after(Op::Write, 2, "power cut"); // the third write
//! assert_eq!(plan.next(Op::Write), None);
//! assert_eq!(plan.next(Op::Read), None); // other operations do not count
//! assert_eq!(plan.next(Op::Write), None);
//! assert_eq!(plan.next(Op::Write), Some("power cut"));
//! assert_eq!(plan.calls(), 4);
//! ```
//!
//! ## Enumerating every crash point
//!
//! Run a scenario once with an empty plan and read [`FaultPlan::calls`]; then,
//! for each operation and every `i` below that count, run it again with
//! `queue_after(op, i, effect)`. Every call the scenario makes gets its turn
//! to fail.

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

// Generated from the manifest and not edited by hand.
#[rustfmt::skip]
pub mod capabilities;

use alloc::vec::Vec;

use rng::Pcg32;

/// The most entries [`FaultPlan::trace`] keeps. Later calls are counted by
/// [`FaultPlan::calls`] but not recorded, so a long run cannot use unbounded
/// memory.
pub const TRACE_LIMIT: usize = 4096;

/// One call to [`FaultPlan::next`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TraceEntry<Op> {
    /// Which call this was, counting from 1.
    pub call: u64,
    /// The operation asked about.
    pub op: Op,
    /// Whether a fault was returned.
    pub injected: bool,
}

/// A fault the test asked for.
struct Queued<Op, Effect> {
    op: Op,
    /// Matching calls still to let through before this fault fires.
    skip: u32,
    effect: Effect,
}

/// The seeded source of random faults.
struct Random<Op, Effect> {
    source: Pcg32,
    /// Chance of a fault per call, in thousandths (0 to 1000).
    per_mille: u16,
    table: Vec<(Op, Effect)>,
    /// Random faults still allowed, so that every run terminates.
    remaining: u32,
}

impl<Op: Copy + PartialEq, Effect: Clone> Random<Op, Effect> {
    fn draw(&mut self, op: Op) -> Option<Effect> {
        let matching = self.table.iter().filter(|(o, _)| *o == op).count();
        if matching == 0 || self.remaining == 0 {
            return None;
        }
        // A number in 0..1000 is below `per_mille` with that many chances in
        // a thousand: never for 0, always for 1000.
        if self.source.next_int_in_range(0, 999) >= i64::from(self.per_mille) {
            return None;
        }
        // `matching >= 1`, so the range is not empty.
        let pick = self.source.next_int_in_range(0, matching as i64 - 1) as usize;
        let (_, effect) = self.table.iter().filter(|(o, _)| *o == op).nth(pick)?;
        self.remaining -= 1;
        Some(effect.clone())
    }
}

/// Which call fails, and how. `Op` names the operations of one fake; `Effect`
/// says what going wrong means for it.
pub struct FaultPlan<Op, Effect> {
    queued: Vec<Queued<Op, Effect>>,
    random: Option<Random<Op, Effect>>,
    trace: Vec<TraceEntry<Op>>,
    calls: u64,
}

impl<Op: Copy + PartialEq, Effect: Clone> Default for FaultPlan<Op, Effect> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Op: Copy + PartialEq, Effect: Clone> FaultPlan<Op, Effect> {
    /// A plan with no faults.
    pub fn new() -> Self {
        FaultPlan {
            queued: Vec::new(),
            random: None,
            trace: Vec::new(),
            calls: 0,
        }
    }

    /// A plan that also injects random faults: each call of an operation that
    /// appears in `table` fails with probability `per_mille / 1000` (values
    /// above 1000 count as 1000), with an effect chosen uniformly among that
    /// operation's entries, at most `max_faults` times in all.
    ///
    /// The same seed and the same calls always give the same faults.
    pub fn random(seed: u64, per_mille: u16, table: Vec<(Op, Effect)>, max_faults: u32) -> Self {
        let mut plan = Self::new();
        plan.random = Some(Random {
            source: Pcg32::new(seed),
            per_mille: per_mille.min(1000),
            table,
            remaining: max_faults,
        });
        plan
    }

    /// The next call of `op` not already claimed by an earlier queued fault
    /// returns `effect`.
    pub fn queue(&mut self, op: Op, effect: Effect) {
        self.queue_after(op, 0, effect);
    }

    /// Like [`queue`](Self::queue), but lets `skip` matching calls through
    /// first. Faults for one operation fire in the order they were queued, and
    /// each one starts counting only once those before it have fired.
    pub fn queue_after(&mut self, op: Op, skip: u32, effect: Effect) {
        self.queued.push(Queued { op, skip, effect });
    }

    /// The fake is about to do `op`: what, if anything, should go wrong?
    #[allow(clippy::should_implement_trait)] // not an iterator: it takes the operation
    pub fn next(&mut self, op: Op) -> Option<Effect> {
        self.calls = self.calls.saturating_add(1);
        let effect = match self.next_queued(op) {
            Some(effect) => Some(effect),
            None => self.random.as_mut().and_then(|r| r.draw(op)),
        };
        if self.trace.len() < TRACE_LIMIT {
            self.trace.push(TraceEntry {
                call: self.calls,
                op,
                injected: effect.is_some(),
            });
        }
        effect
    }

    /// Only the oldest queued fault for `op` is looked at.
    fn next_queued(&mut self, op: Op) -> Option<Effect> {
        let index = self.queued.iter().position(|q| q.op == op)?;
        let fault = &mut self.queued[index];
        if fault.skip > 0 {
            fault.skip -= 1;
            return None;
        }
        Some(self.queued.remove(index).effect)
    }

    /// Queued faults that have not fired yet.
    pub fn pending(&self) -> usize {
        self.queued.len()
    }

    /// How many times [`next`](Self::next) has been called.
    pub fn calls(&self) -> u64 {
        self.calls
    }

    /// The first [`TRACE_LIMIT`] calls, in order.
    pub fn trace(&self) -> &[TraceEntry<Op>] {
        &self.trace
    }
}

/// Compiles and runs the README's example with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
