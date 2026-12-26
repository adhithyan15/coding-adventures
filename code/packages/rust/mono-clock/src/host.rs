//! The host adapter: the only code here that touches the operating system.
//!
//! Construct a [`StdClock`] in a program's `main` and pass it inwards. No
//! reusable crate may construct one, and nothing defaults to it.

use core::time::Duration;
use std::time::Instant;

use crate::{MonoClock, Pacer, Ticks};

/// `std::time::Instant` measured from the moment of construction.
///
/// **Suspend is not counted** on Linux and macOS: while the machine sleeps,
/// this clock stands still. A lease or deadline held across sleep still looks
/// valid on resume, although other hosts may long since have given it up.
/// Leases shared between hosts need a clock adapter that counts suspended
/// time, or fencing tokens that the resource checks (DQ02, "Fencing").
#[derive(Clone, Copy, Debug)]
pub struct StdClock {
    origin: Instant,
}

impl StdClock {
    /// Starts a clock whose tick zero is now.
    #[allow(clippy::new_without_default)] // a `Default` would hide the clock read
    pub fn new() -> Self {
        StdClock {
            origin: Instant::now(),
        }
    }
}

impl MonoClock for StdClock {
    fn now(&self) -> Ticks {
        let micros = Instant::now()
            .saturating_duration_since(self.origin)
            .as_micros();
        Ticks(u64::try_from(micros).unwrap_or(u64::MAX))
    }
}

impl Pacer for StdClock {
    fn pause(&mut self, d: Duration) {
        std::thread::sleep(d);
    }
}
