//! The clock a virtual board shares with its host.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use board_vm_fake_peripherals::Timebase;

/// Virtual microseconds, shared by every clone. It starts at zero and only
/// moves when somebody moves it, so a run takes no real time and the same
/// program gives the same times.
#[derive(Debug, Clone, Default)]
pub struct SharedClock(Arc<AtomicU64>);

impl Timebase for SharedClock {
    fn now_us(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }

    fn elapse_us(&self, delta_us: u64) {
        // Saturating: time never wraps back to the start.
        let mut now = self.0.load(Ordering::SeqCst);
        while let Err(changed) = self.0.compare_exchange_weak(
            now,
            now.saturating_add(delta_us),
            Ordering::SeqCst,
            Ordering::SeqCst,
        ) {
            now = changed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clones_share_time_and_it_stops_at_the_end() {
        let clock = SharedClock::default();
        let other = clock.clone();
        clock.elapse_us(5);
        assert_eq!(other.now_us(), 5);
        other.elapse_us(u64::MAX);
        assert_eq!(clock.now_us(), u64::MAX);
    }
}
