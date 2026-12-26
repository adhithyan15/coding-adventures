//! # Execution budgets (VER06 §10.2, VER05 §5.3)
//!
//! Code under test can fail without returning and without panicking: it can
//! go on for too long, or ask for too much memory. An [`ExecBudget`] is how the
//! engines notice.
//!
//! The memory ceiling is a **detector, not a limiter**. It reads the counting
//! allocator's tally at each tick and once the target has returned; it never
//! refuses a request. A single request the system cannot satisfy still aborts
//! the process.
//!
//! ## Why the budget is cooperative
//!
//! Rust cannot stop a thread from outside. A watchdog can notice that a thread
//! is stuck but must then leave it running (burning a core, holding locks) or
//! kill the whole process. A step counter the target polls has neither problem,
//! and it is **deterministic**: the same input trips at the same tick on every
//! machine, so a timeout finding replays. The price is honest and stated: a
//! loop that never calls [`ExecBudget::tick`] and never returns is not
//! detected.
//!
//! ```text
//!   while !done {            tick 1 ── ok
//!       budget.tick();       tick 2 ── ok
//!       step();              tick 3 ── over max_steps: unwind out of the target
//!   }
//! ```
//!
//! ## Why tripping unwinds
//!
//! `tick` could return `false`, but then a loop that ignores the answer would
//! spin for ever. Unwinding leaves the loop whether the target cooperates or
//! not. It uses [`resume_unwind`], which does **not** run the panic hook, so a
//! tripped budget is silent. The trip is also remembered in the [`ExecBudget`],
//! so a target that catches the unwind itself still gets a timeout.
//!
//! This module never reads a clock. A deadline exists only with a clock the
//! caller passed in (CLAUDE.md rule 17).

use std::cell::Cell;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::time::Duration;

use crate::capture::{drop_contained, panic_digest, panic_message};
use crate::counting_alloc::{thread_stats, AllocStats};

/// A wall-clock limit together with the clock that measures it.
///
/// The two travel together so that "a time limit with no clock" cannot be
/// written down. `clock` returns time since any fixed origin.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct Deadline<'a> {
    pub limit: Duration,
    pub clock: &'a dyn Fn() -> Duration,
}

impl<'a> Deadline<'a> {
    pub fn new(limit: Duration, clock: &'a dyn Fn() -> Duration) -> Self {
        Deadline { limit, clock }
    }
}

impl std::fmt::Debug for Deadline<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Deadline")
            .field("limit", &self.limit)
            .finish_non_exhaustive()
    }
}

/// Per-execution limits shared by the fuzz and property engines. The default
/// limits nothing. Built with the methods below, so that a new limit can never
/// break a caller.
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct Limits<'a> {
    /// Ticks allowed per execution.
    pub max_steps: Option<u64>,
    /// Elapsed time allowed per execution.
    pub deadline: Option<Deadline<'a>>,
}

impl<'a> Limits<'a> {
    pub fn max_steps(mut self, ticks: u64) -> Self {
        self.max_steps = Some(ticks);
        self
    }

    pub fn deadline(mut self, deadline: Deadline<'a>) -> Self {
        self.deadline = Some(deadline);
        self
    }
}

/// Why a budget tripped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Trip {
    /// `max_steps` ticks were used up.
    Steps,
    /// The deadline passed.
    Time,
    /// More bytes were requested than the allocation ceiling allows.
    Alloc,
}

/// The handle one execution polls. Created by the engine, one per execution.
pub struct ExecBudget<'a> {
    limits: Limits<'a>,
    max_alloc_bytes: Option<u64>,
    started: Option<Duration>,
    alloc_start: AllocStats,
    steps: Cell<u64>,
    tripped: Cell<Option<Trip>>,
}

impl<'a> ExecBudget<'a> {
    fn new(limits: Limits<'a>, max_alloc_bytes: Option<u64>) -> Self {
        let started = limits.deadline.map(|d| (d.clock)());
        ExecBudget {
            limits,
            max_alloc_bytes,
            started,
            // Read last, so anything the clock allocated is not charged.
            alloc_start: thread_stats(),
            steps: Cell::new(0),
            tripped: Cell::new(None),
        }
    }

    /// Record one unit of work, and unwind out of the target if any limit is
    /// now exceeded. Call it once per iteration of every loop whose length
    /// depends on the input.
    ///
    /// Called while the thread is already unwinding (from a destructor), it
    /// only records the trip: a second unwind there would abort the process.
    pub fn tick(&self) {
        let steps = self.steps.get().saturating_add(1);
        self.steps.set(steps);
        if self.tripped.get().is_none() {
            let trip = if self.limits.max_steps.is_some_and(|max| steps > max) {
                Some(Trip::Steps)
            } else {
                self.exceeded_resources()
            };
            self.tripped.set(trip);
        }
        if self.tripped.get().is_some() && !std::thread::panicking() {
            resume_unwind(Box::new(BudgetUnwind));
        }
    }

    /// Ticks used so far.
    pub fn steps(&self) -> u64 {
        self.steps.get()
    }

    /// The first limit exceeded, if any.
    pub fn tripped(&self) -> Option<Trip> {
        self.tripped.get()
    }

    /// The limits that can be read at any moment: memory, then time.
    fn exceeded_resources(&self) -> Option<Trip> {
        if let Some(max) = self.max_alloc_bytes {
            if thread_stats().since(self.alloc_start).bytes_allocated > max {
                return Some(Trip::Alloc);
            }
        }
        let (deadline, started) = (self.limits.deadline?, self.started?);
        // Saturating: an injected clock that runs backwards reads as "no time
        // has passed", never as a panic in the engine.
        ((deadline.clock)().saturating_sub(started) > deadline.limit).then_some(Trip::Time)
    }
}

/// The payload a tripped budget unwinds with.
struct BudgetUnwind;

/// How one guarded execution ended.
#[derive(Debug)]
pub(crate) enum Guarded<R> {
    Completed(R),
    Panicked {
        /// The stored copy, cut to a bound.
        message: String,
        /// The signature hash of the whole message; `None` when the payload
        /// was not a string and `message` is a placeholder.
        digest: Option<u32>,
    },
    Tripped(Trip),
}

/// Run `f` once under `limits`, turning panics and trips into values.
///
/// Priority, highest first:
///
/// 1. a trip recorded by `tick` (even if `f` swallowed the unwind),
/// 2. a panic,
/// 3. a ceiling or deadline found exceeded once `f` returned.
///
/// So memory allocated while panicking never turns a crash into an OOM.
pub(crate) fn run_guarded<'a, R>(
    limits: Limits<'a>,
    max_alloc_bytes: Option<u64>,
    f: impl FnOnce(&ExecBudget<'a>) -> R,
) -> Guarded<R> {
    let budget = ExecBudget::new(limits, max_alloc_bytes);
    let result = catch_unwind(AssertUnwindSafe(|| f(&budget)));
    let at_return = budget.exceeded_resources();
    let tripped = budget.tripped.get();
    match result {
        Ok(value) => match tripped.or(at_return) {
            Some(trip) => {
                drop_contained(value);
                Guarded::Tripped(trip)
            }
            None => Guarded::Completed(value),
        },
        Err(payload) => {
            if let Some(trip) = tripped {
                drop_contained(payload);
                Guarded::Tripped(trip)
            } else {
                let digest = panic_digest(&*payload);
                Guarded::Panicked {
                    message: panic_message(payload),
                    digest,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEPS_3: Limits<'static> = Limits {
        max_steps: Some(3),
        deadline: None,
    };

    #[test]
    fn steps_are_allowed_up_to_the_maximum_exactly() {
        let ok = run_guarded(STEPS_3, None, |b| {
            (0..3).for_each(|_| b.tick());
            b.steps()
        });
        assert!(matches!(ok, Guarded::Completed(3)));
        let over = run_guarded(STEPS_3, None, |b| loop {
            b.tick();
        });
        assert!(matches!(over, Guarded::<()>::Tripped(Trip::Steps)));
    }

    #[test]
    fn a_swallowed_trip_is_still_a_trip_and_keeps_unwinding() {
        let outcome = run_guarded(STEPS_3, None, |b| {
            for _ in 0..10 {
                let _ = catch_unwind(AssertUnwindSafe(|| b.tick()));
            }
            assert_eq!(b.tripped(), Some(Trip::Steps));
            "done"
        });
        assert!(matches!(outcome, Guarded::Tripped(Trip::Steps)));
    }

    #[test]
    fn a_tick_from_a_destructor_during_a_panic_does_not_abort() {
        struct TickOnDrop<'a, 'b>(&'a ExecBudget<'b>);
        impl Drop for TickOnDrop<'_, '_> {
            fn drop(&mut self) {
                self.0.tick();
                self.0.tick();
            }
        }
        let limits = Limits {
            max_steps: Some(0),
            deadline: None,
        };
        let outcome = run_guarded(limits, None, |b| -> () {
            let _guard = TickOnDrop(b);
            panic!("boom");
        });
        // The trip recorded during the unwind outranks the panic.
        assert!(matches!(outcome, Guarded::Tripped(Trip::Steps)));
    }

    #[test]
    fn a_fake_clock_trips_the_deadline_at_a_tick_and_at_return() {
        let now = Cell::new(Duration::ZERO);
        let clock = || now.get();
        let limits = Limits {
            max_steps: None,
            deadline: Some(Deadline {
                limit: Duration::from_millis(10),
                clock: &clock,
            }),
        };
        let at_tick = run_guarded(limits, None, |b| loop {
            now.set(now.get() + Duration::from_millis(3));
            b.tick();
        });
        assert!(matches!(at_tick, Guarded::<()>::Tripped(Trip::Time)));
        let at_return = run_guarded(limits, None, |_| {
            now.set(now.get() + Duration::from_millis(11))
        });
        assert!(matches!(at_return, Guarded::Tripped(Trip::Time)));
        // Exactly the limit is allowed, and a clock running backwards is too.
        let exact = run_guarded(limits, None, |_| {
            now.set(now.get() + Duration::from_millis(10))
        });
        assert!(matches!(exact, Guarded::Completed(())));
        let backwards = run_guarded(limits, None, |_| now.set(Duration::ZERO));
        assert!(matches!(backwards, Guarded::Completed(())));
        assert!(format!("{limits:?}").contains("Deadline"));
    }

    #[test]
    fn the_allocation_ceiling_trips_at_a_tick_and_at_return() {
        let at_return = run_guarded(Limits::default(), Some(100), |_| {
            std::hint::black_box(vec![0u8; 101]).len()
        });
        assert!(matches!(at_return, Guarded::Tripped(Trip::Alloc)));
        let under = run_guarded(Limits::default(), Some(100), |_| {
            std::hint::black_box(vec![0u8; 100]).len()
        });
        assert!(matches!(under, Guarded::Completed(100)));
        let at_tick = run_guarded(Limits::default(), Some(1000), |b| {
            let mut kept = Vec::new();
            loop {
                kept.push(std::hint::black_box(vec![0u8; 64]));
                b.tick();
            }
        });
        assert!(matches!(at_tick, Guarded::<()>::Tripped(Trip::Alloc)));
    }
}
