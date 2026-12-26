//! Leases and fencing tokens: the whole rule for "may this holder still act?".
//!
//! Kept apart from the queue on purpose. A generic fencing-token and lease
//! brick can replace this module without the queue's methods changing.
//!
//! ```text
//!   claim:  fence = previous + 1            (only ever rises)
//!   admit:  presented fence == current fence
//!   stands: now < until                     (over from the deadline itself)
//!   until:  Wait::after(now, length)        (DIO01: one tick past now+length,
//!                                            because `now` was rounded down)
//! ```
//!
//! The clock is monotonic and passed in; nothing here reads time, writes a
//! record or knows what is being leased.

use core::time::Duration;

use mono_clock::{MonoClock, Ticks, Wait};

/// One reading of the queue's time source, as the clock [`Wait`] asks for.
struct At(Ticks);

impl MonoClock for At {
    fn now(&self) -> Ticks {
        self.0
    }
}

/// The deadline `length` after the reading `now`, never early.
pub(crate) fn deadline(now: Ticks, length: Duration) -> Wait {
    Wait::after(&At(now), length)
}

/// How long one holder may act. `length` is kept so that a renewal restarts
/// the lease for as long as it was first given; `None` never lapses.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Lease {
    until: Option<Wait>,
    length: Option<Duration>,
}

impl Lease {
    pub(crate) fn starting(now: Ticks, length: Option<Duration>) -> Self {
        Lease {
            until: length.map(|l| deadline(now, l)),
            length,
        }
    }

    /// Whether the deadline has been reached.
    pub(crate) fn lapsed(&self, now: Ticks) -> bool {
        self.until.is_some_and(|until| until.is_expired(now))
    }

    /// Restarts from `now`. The caller checks [`lapsed`](Self::lapsed) first:
    /// a lease that is over is never brought back.
    pub(crate) fn renew(&mut self, now: Ticks) {
        *self = Lease::starting(now, self.length);
    }
}

/// The fence of the next claim; `None` if the counter is exhausted.
pub(crate) fn next(previous: u64) -> Option<u64> {
    previous.checked_add(1)
}

/// Whether a token carrying `presented` is the one that holds `current`.
pub(crate) fn admits(current: u64, presented: u64) -> bool {
    current == presented
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lease_stands_until_its_deadline_and_not_at_it() {
        let mut lease = Lease::starting(Ticks(5), Some(Duration::from_micros(10)));
        // The reading of 5 may have been nearly 6, so 15 may be too early.
        assert!(!lease.lapsed(Ticks(15)));
        assert!(lease.lapsed(Ticks(16)));
        lease.renew(Ticks(14));
        assert!(!lease.lapsed(Ticks(24)));
        assert!(lease.lapsed(Ticks(25)));
        assert!(lease.lapsed(Ticks(u64::MAX)));
        assert!(!Lease::starting(Ticks(0), None).lapsed(Ticks(u64::MAX)));
    }

    #[test]
    fn fences_only_rise_and_only_the_current_one_is_admitted() {
        assert_eq!(next(7), Some(8));
        assert_eq!(next(u64::MAX), None);
        assert!(admits(8, 8));
        assert!(!admits(8, 7));
        assert!(!admits(8, 9));
    }
}
