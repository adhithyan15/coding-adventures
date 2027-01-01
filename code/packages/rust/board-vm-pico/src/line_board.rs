//! # The Pico over lines (BVM28, "The Pico, in brief")
//!
//! The same [`LineBackend`] as every other board; this module says only what
//! is particular to the RP2040, in [`PicoPolicy`], and makes the backend a
//! [`PicoBackend`].
//!
//! ## PWM: the pin picks the channel
//!
//! The RP2040 has eight PWM slices of two channels each, and the wiring from
//! pins to them is fixed: GP*n* is slice `(n / 2) % 8`, channel `n % 2`.
//! Numbering the sixteen channels `2 * slice + channel` gives just `n % 16`:
//!
//! ```text
//!   channel   0   1   2  ...  11  12  13  14  15
//!   pins    0,16 1,17 2,18 ... 11,27 12,28 13  14  15
//! ```
//!
//! So two pins sixteen apart are one output: while one is driven, the other is
//! `ResourceBusy`.
//!
//! The policy covers PWM, ADC and I2C already, but [`PicoBackend`] has no
//! slots for them yet: the board offers GPIO and time.

use crate::PicoBackend;
use board_vm_line_backend::{
    BoardPolicy, Clock, GpioLines, I2cBus, LineBackend, LinkPoll, RxRing, Watchdog,
};
use board_vm_runtime::{GpioMode, HalError, Level};

/// BVM27's `rx_buffer_bytes` for the Pico.
pub const PICO_RX_BUFFER_BYTES: usize = 4096;

/// The ring the USB interrupt, or a poll, fills.
pub type PicoRxRing = RxRing<PICO_RX_BUFFER_BYTES>;

/// I2C bus 0, on GP4 (SDA) and GP5 (SCL).
pub const PICO_I2C_BUS: I2cBus = I2cBus {
    bus: 0,
    sda: 4,
    scl: 5,
};

/// The RP2040's figures. The I2C bound and the guard are provisional, as on
/// the ESP32 (BVM28, "I2C: the bound").
pub struct PicoPolicy;

impl BoardPolicy for PicoPolicy {
    const I2C_BUSES: &'static [I2cBus] = &[PICO_I2C_BUS];
    const I2C_MAX_WRITE: usize = board_vm_ir::MAX_BYTE_BUFFER_LEN;
    const I2C_MAX_READ: usize = board_vm_ir::MAX_BYTE_BUFFER_LEN;
    const I2C_BOUND_US: u32 = 25_000;
    const I2C_GUARD_MS: u32 = 50;
    const I2C_RECOVERY_BOUND_US: u32 = 5_000;
    /// The RP2040's converter gives 12 bits (fewer of them are accurate).
    const ADC_BITS: u8 = 12;
    const ADC_BOUND_US: u32 = 1_000;
    const PWM_CHANNELS: u8 = 16;

    fn pwm_channel(pin: u8) -> Option<u8> {
        Some(pin % Self::PWM_CHANNELS)
    }
}

/// The released image's backend: GPIO and time. The image names this type.
pub type PicoReleased<L> = LineBackend<L, PicoPolicy, (), (), ()>;

impl<L: GpioLines + Clock + Watchdog + LinkPoll> PicoBackend for PicoReleased<L> {
    fn configure_gpio(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError> {
        LineBackend::configure_gpio(self, pin, mode)
    }

    fn write_gpio(&mut self, pin: u8, level: Level) -> Result<(), HalError> {
        LineBackend::write_gpio(self, pin, level)
    }

    fn read_gpio(&mut self, pin: u8) -> Result<Level, HalError> {
        LineBackend::read_gpio(self, pin)
    }

    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        LineBackend::sleep_ms(self, duration_ms)
    }

    fn now_ms(&self) -> u32 {
        LineBackend::now_ms(self)
    }

    fn release_gpio(&mut self, pin: u8) -> Result<(), HalError> {
        LineBackend::release_gpio(self, pin)
    }
}
