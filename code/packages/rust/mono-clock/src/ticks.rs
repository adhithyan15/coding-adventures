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
/// Rounding up means a short duration never becomes zero: "1 ns" is one tick.
fn micros_rounded_up(d: Duration) -> u64 {
    u64::try_from(d.as_nanos().div_ceil(1_000)).unwrap_or(u64::MAX)
}

impl Ticks {
    /// The instant `d` later (rounded up to a whole microsecond).
    ///
    /// This is tick arithmetic, not a deadline: a reading may be almost a
    /// whole tick old already. Use [`Wait::after`] for deadlines.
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
    /// The deadline `d` from the clock's current instant; never early.
    ///
    /// A reading is the true time rounded *down*, so up to one tick of the
    /// current microsecond may already be gone. For a nonzero `d` the deadline
    /// therefore gets one extra tick:
    ///
    /// ```text
    /// true time     0.999 us ........ 1.000 us ........ 2.000 us
    /// reading       0                 1                 2
    /// after(1 us)   starts            only 1 ns gone    expires (tick 2)
    /// ```
    ///
    /// A zero `d` is expired at once. The result saturates at the last tick.
    ///
    /// Clamp a timeout that came from an untrusted source (a peer, a file, a
    /// user) with [`Wait::after_capped`]: a huge one is effectively "forever".
    pub fn after(clock: &dyn MonoClock, d: Duration) -> Wait {
        let extra = u64::from(!d.is_zero());
        let deadline = clock.now().saturating_add(d);
        Wait::Until(Ticks(deadline.0.saturating_add(extra)))
    }

    /// [`Wait::after`] with `d` limited to `max`, for untrusted timeouts.
    pub fn after_capped(clock: &dyn MonoClock, d: Duration, max: Duration) -> Wait {
        Wait::after(clock, d.min(max))
    }

    /// Whether another attempt is allowed after one has failed. **Retry loops
    /// test this**, not [`Wait::is_expired`]: `NoWait` never expires, so a
    /// loop on `is_expired` would retry it for ever.
    ///
    /// False for `NoWait`, and false once the deadline is reached. A stopped
    /// clock never reaches it, so also bound the number of attempts.
    pub fn may_retry(&self, now: Ticks) -> bool {
        match *self {
            Wait::NoWait => false,
            Wait::Until(deadline) => now < deadline,
        }
    }

    /// Whether the deadline has been reached at `now`.
    ///
    /// `NoWait` is never "expired": it still allows its one attempt, and
    /// reporting it as expired would make callers skip that attempt. To decide
    /// whether to try *again*, use [`Wait::may_retry`].
    pub fn is_expired(&self, now: Ticks) -> bool {
        match *self {
            Wait::NoWait => false,
            Wait::Until(deadline) => now >= deadline,
        }
    }
}
