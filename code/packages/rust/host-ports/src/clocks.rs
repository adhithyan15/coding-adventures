//! Port 5: time and randomness.
//!
//! [`Clock`] and [`Pacer`] are `mono-clock`'s traits under the spec's names,
//! so there is one notion of an instant in the whole stack.

pub use mono_clock::{MonoClock as Clock, Pacer};

/// The date, which the host may correct at any moment.
pub trait WallClock {
    /// Seconds since 1970, or `None` when the clock has not been set (a board
    /// with no battery just after power-on). Never guess.
    fn unix_seconds(&self) -> Option<u64>;
}

/// Why there are no random bytes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EntropyError {
    Unavailable,
    Os(i64),
}

/// Cryptographically strong random bytes.
pub trait Entropy {
    /// Fills all of `buf`, or fails; after a failure its contents mean
    /// nothing. There is no weaker fallback.
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), EntropyError>;
}
