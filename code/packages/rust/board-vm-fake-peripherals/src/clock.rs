//! The one clock every part and the bus share.
//!
//! BVM26 §6 "One timebase": a host sleep and an on-board `sleep_ms` must move
//! the same time, or a test could see a sensor finish a measurement that the
//! board never waited for. So the clock is **injected**: whoever builds the
//! bus owns it and hands out shared references.

use core::cell::Cell;

/// Microseconds since the start of the simulation.
///
/// `elapse_us` moves time forward. The bus uses it to account for the time
/// bytes take on the wire (and for clock stretching); a scheduler uses it to
/// implement sleep.
pub trait Timebase {
    /// The current virtual time.
    fn now_us(&self) -> u64;
    /// Move time forward. Time never goes backwards.
    fn elapse_us(&self, delta_us: u64);
}

/// A borrowed clock is a clock, so a [`FakeBus`](crate::FakeBus) can borrow
/// one or own one.
impl<T: Timebase + ?Sized> Timebase for &T {
    fn now_us(&self) -> u64 {
        (**self).now_us()
    }

    fn elapse_us(&self, delta_us: u64) {
        (**self).elapse_us(delta_us);
    }
}

/// The plain implementation: a counter in a [`Cell`], so that many holders of
/// `&VirtualClock` can advance it without `&mut`.
#[derive(Debug, Default)]
pub struct VirtualClock {
    now_us: Cell<u64>,
}

impl VirtualClock {
    /// A clock at time zero.
    pub const fn new() -> Self {
        Self {
            now_us: Cell::new(0),
        }
    }
}

impl Timebase for VirtualClock {
    fn now_us(&self) -> u64 {
        self.now_us.get()
    }

    fn elapse_us(&self, delta_us: u64) {
        self.now_us.set(self.now_us.get().saturating_add(delta_us));
    }
}
