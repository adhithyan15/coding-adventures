//! The pure core: an integer instant, the two clock contracts and deadlines.

use core::time::Duration;

/// An instant: microseconds since an arbitrary start.
///
/// 2^64 microseconds is more than 584,000 years, so a real clock never
/// reaches the end; all arithmetic still *saturates* (sticks at the limit)
/// instead of wrapping round to zero, because a deadline that wraps would
/// look as if it had already passed, or never would.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Ticks(pub u64);

/// A duration in whole microseconds, **rounded up**, capped at `u64::MAX`.
///
/// Rounding up means a deadline is never early: waiting "at least 1 ns" waits
/// at least one microsecond, not zero.
fn micros_rounded_up(d: Duration) -> u64 {
    u64::try_from(d.as_nanos().div_ceil(1_000)).unwrap_or(u64::MAX)
}

impl Ticks {
    /// The instant `d` later (rounded up to a whole microsecond).
    pub fn saturating_add(self, d: Duration) -> Ticks {
        Ticks(self.0.saturating_add(micros_rounded_up(d)))
    }

    /// How long after `earlier` this instant is; zero if `earlier` is later.
    pub fn saturating_since(self, earlier: Ticks) -> Duration {
        Duration::from_micros(self.0.saturating_sub(earlier.0))
    }
}

/// A source of instants that never decreases.
pub trait MonoClock {
    /// The current instant.
    fn now(&self) -> Ticks;
}

/// Something that can let time pass (sleep on a host, spin on a board,
/// advance a simulated clock in a test).
pub trait Pacer {
    /// Returns once at least `d` has passed.
    fn pause(&mut self, d: Duration);
}

/// How long a blocking call may take. Every such call accepts one.
///
/// There is deliberately no "forever" variant: an unbounded wait on a broken
/// device would hang the program.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wait {
    /// Make one attempt and return at once.
    NoWait,
    /// Give up at this instant.
    Until(Ticks),
}

impl Wait {
    /// The deadline `d` from the clock's current instant.
    pub fn after(clock: &dyn MonoClock, d: Duration) -> Wait {
        Wait::Until(clock.now().saturating_add(d))
    }

    /// Whether the deadline has been reached at `now`.
    ///
    /// `NoWait` is never "expired": it still allows its one attempt, and
    /// reporting it as expired would make callers skip that attempt.
    pub fn is_expired(&self, now: Ticks) -> bool {
        match *self {
            Wait::NoWait => false,
            Wait::Until(deadline) => now >= deadline,
        }
    }
}
