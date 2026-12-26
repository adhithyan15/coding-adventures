//! Port 5: a clock that stops, a date that lies, randomness that runs out.

use core::cell::{Cell, RefCell};
use core::time::Duration;

use fault_plan::FaultPlan;
use mono_clock::{MonoClock, Pacer, SimClock, Ticks};

use crate::{Entropy, EntropyError, WallClock};

/// A monotonic clock that can stall: time stands still however long anyone
/// pauses. (It can never go back; no fake should.)
#[derive(Default)]
pub struct FakeClock {
    sim: SimClock,
    stalled: Cell<bool>,
}

impl FakeClock {
    /// A fake over `sim`, so other fakes can share its time.
    pub fn new(sim: SimClock) -> Self {
        FakeClock {
            sim,
            stalled: Cell::new(false),
        }
    }

    pub fn stall(&self) {
        self.stalled.set(true);
    }

    pub fn resume(&self) {
        self.stalled.set(false);
    }
}

impl MonoClock for FakeClock {
    fn now(&self) -> Ticks {
        self.sim.now()
    }
}

impl Pacer for FakeClock {
    fn pause(&mut self, d: Duration) {
        if !self.stalled.get() {
            self.sim.advance(d);
        }
    }
}

/// What a wall clock can get wrong. Each stays until the next.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WallEffect {
    /// Nobody has set it.
    Unset,
    /// It says this, which may be nonsense.
    Wrong(u64),
    /// It is set back by this many seconds.
    StepBack(u64),
    /// Someone corrects it.
    Right,
}

/// The wall clock fake: a true time, and what the clock claims.
pub struct FakeWallClock {
    truth: u64,
    plan: RefCell<FaultPlan<(), WallEffect>>,
    shown: Cell<Option<u64>>,
}

impl FakeWallClock {
    pub fn new(unix_seconds: u64) -> Self {
        FakeWallClock {
            truth: unix_seconds,
            plan: RefCell::new(FaultPlan::new()),
            shown: Cell::new(Some(unix_seconds)),
        }
    }

    pub fn inject(&self, effect: WallEffect) {
        self.plan.borrow_mut().queue((), effect);
    }
}

impl WallClock for FakeWallClock {
    fn unix_seconds(&self) -> Option<u64> {
        if let Some(effect) = self.plan.borrow_mut().next(()) {
            self.shown.set(match effect {
                WallEffect::Unset => None,
                WallEffect::Wrong(t) => Some(t),
                WallEffect::StepBack(by) => self.shown.get().map(|t| t.saturating_sub(by)),
                WallEffect::Right => Some(self.truth),
            });
        }
        self.shown.get()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EntropyEffect {
    Fail(EntropyError),
}

/// Predictable "randomness" for tests: a counter, so no two fills agree.
/// **Never** for a real key, and only compiled with the `fake` feature.
#[derive(Default)]
pub struct FakeEntropy {
    next: u8,
    plan: FaultPlan<(), EntropyEffect>,
}

impl FakeEntropy {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn inject(&mut self, effect: EntropyEffect) {
        self.plan.queue((), effect);
    }
}

impl Entropy for FakeEntropy {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), EntropyError> {
        if let Some(EntropyEffect::Fail(error)) = self.plan.next(()) {
            return Err(error);
        }
        for byte in buf {
            self.next = self.next.wrapping_add(1);
            *byte = self.next;
        }
        Ok(())
    }
}
