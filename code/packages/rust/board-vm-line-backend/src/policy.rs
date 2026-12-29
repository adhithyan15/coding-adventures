//! What differs between boards, as constants. There are no defaults: a board
//! that does not state a bound does not compile.

/// One I2C bus and the pins it is wired to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct I2cBus {
    pub bus: u8,
    pub sda: u8,
    pub scl: u8,
}

pub trait BoardPolicy {
    const I2C_BUSES: &'static [I2cBus];
    /// The longest write and read the peripheral takes in one transfer, each
    /// at most 32 (what a `bytes` value holds).
    const I2C_MAX_WRITE: usize;
    const I2C_MAX_READ: usize;
    /// The expected bound of one transfer, passed to the line.
    const I2C_BOUND_US: u32;
    /// How long the per-call guard allows one transfer before it resets.
    const I2C_GUARD_MS: u32;
    /// The bound of a whole bus recovery.
    const I2C_RECOVERY_BOUND_US: u32;
    /// Width of a conversion result, 8 to 16 bits.
    const ADC_BITS: u8;
    const ADC_BOUND_US: u32;
    /// PWM channels, at most [`crate::LineBackend::MAX_PWM_CHANNELS`].
    const PWM_CHANNELS: u8;

    /// The one channel `pin` can use, or `None` if any free channel will do.
    fn pwm_channel(pin: u8) -> Option<u8>;
}
