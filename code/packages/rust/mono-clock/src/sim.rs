//! The fake clock. It moves only when told to, so a test that hangs on a
//! deadline fails the same way every time instead of sleeping.

use alloc::rc::Rc;
use core::cell::Cell;
use core::time::Duration;

use crate::{MonoClock, Pacer, Ticks};

/// A simulated monotonic clock starting at tick zero.
///
/// Cloning gives another *handle* to the same clock, not a second clock: a
/// test keeps one handle and gives another to the code under test.
///
/// ```
/// # use mono_clock::{MonoClock, SimClock, Ticks};
/// let clock = SimClock::new();
/// let other = clock.clone();
/// clock.advance(core::time::Duration::from_millis(2));
/// assert_eq!(other.now(), Ticks(2_000));
/// ```
#[derive(Clone, Debug, Default)]
pub struct SimClock {
    now: Rc<Cell<u64>>,
}

impl SimClock {
    /// A clock at tick zero.
    pub fn new() -> Self {
        Self::default()
    }

    /// Moves time forward by `d` (rounded up to a whole microsecond,
    /// saturating at the largest instant).
    pub fn advance(&self, by: Duration) {
        self.now.set(Ticks(self.now.get()).saturating_add(by).0);
    }
}

impl MonoClock for SimClock {
    fn now(&self) -> Ticks {
        Ticks(self.now.get())
    }
}

impl Pacer for SimClock {
    /// Pausing on a simulated clock is just moving it forward.
    fn pause(&mut self, d: Duration) {
        self.advance(d);
    }
}
