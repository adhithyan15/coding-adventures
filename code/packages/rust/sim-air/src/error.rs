//! What the air refuses, and how a run fails.

use core::fmt;

/// A bounded resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// Devices, interferers included.
    Devices,
    /// Events waiting to happen.
    PendingEvents,
    /// Transmissions still able to disturb a reception.
    History,
    /// Fault rules and script actions.
    Script,
    /// Alarms of one device.
    Alarms,
    /// Stretches of other power over one reception. Ends the run.
    Intervals,
}

/// Why something was refused. A refused call changes nothing.
///
/// [`AirError::TraceFull`], [`AirError::BudgetExhausted`], [`AirError::Livelock`],
/// [`AirError::TimeOverflow`] and `LimitReached(Limit::Intervals)` end the run: every later call returns the
/// same error, so a partial run cannot pass for a whole one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AirError {
    /// No such device, or an interferer used as a radio.
    UnknownDevice,
    /// A value outside its documented range.
    InvalidValue,
    /// A bounded resource is full.
    LimitReached(Limit),
    /// The radio is off, or already has a frame outstanding.
    Busy,
    /// The radio is not on a channel.
    Off,
    /// The frame is empty or longer than the profile allows.
    BadLength,
    /// The buffer is too small for the next event, which is kept.
    BufferTooSmall {
        /// Bytes needed.
        needed: usize,
    },
    /// The trace is full.
    TraceFull,
    /// More events than the run's budget.
    BudgetExhausted,
    /// Work kept appearing without time moving.
    Livelock,
    /// A time would reach 2^63 nanoseconds.
    TimeOverflow,
    /// Fault rules or script actions that never happened.
    Unfired {
        /// How many.
        count: usize,
    },
}

impl fmt::Display for AirError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "simulated air: {self:?}")
    }
}

impl core::error::Error for AirError {}
