//! # The DevKit V1 over lines (BVM28, "One backend and a policy")
//!
//! The decisions live in `board-vm-line-backend`, once, for every board. This
//! module says what is particular to the ESP32 DevKit V1 (its [`DevKitV1`]
//! policy), and makes a [`LineBackend`] an [`Esp32Backend`].
//!
//! The **image** chooses the slots, by writing the three markers:
//!
//! ```text
//!   LineBackend<EspLines, DevKitV1, Absent,  Absent, Absent>    GPIO and time
//!   LineBackend<EspLines, DevKitV1, Present, Absent, Absent>    ... and I2C
//!                                    I2C      ADC     PWM
//! ```
//!
//! A `Present` marker demands the matching lines: `Present` I2C over lines
//! without `I2cLine` does not compile.
//!
//! The trait implementations are written out once per combination by the macro
//! below. Generic ones would be circular (a `Present` slot needs the feature
//! trait, whose supertrait `Esp32Backend` needs the slot), and the compiler
//! rejects the circle.

use crate::{
    Absent, Esp32AdcBackend, Esp32Backend, Esp32I2cBackend, Esp32PwmBackend, Present,
    ESP32_DEVKIT_V1_I2C_BUSES, ESP32_I2C_MAX_TRANSFER_BYTES,
};
use board_vm_line_backend::{
    AdcLine, BoardPolicy, CallGuard, Clock, GpioLines, I2cBus, I2cLine, I2cPins, LineBackend,
    LinkPoll, PwmLines, RxRing, Watchdog,
};
use board_vm_runtime::{ByteBuffer, GpioMode, HalError, Level};

/// The longest wire frame the ESP32 server takes.
pub const ESP32_WIRE_FRAME_BYTES: usize = 1024;

/// BVM27's `rx_buffer_bytes` for the ESP32.
pub const ESP32_RX_BUFFER_BYTES: usize = 4096;

/// The ring the UART interrupt fills.
pub type Esp32RxRing = RxRing<ESP32_RX_BUFFER_BYTES>;

const _: () = assert!(ESP32_RX_BUFFER_BYTES >= ESP32_WIRE_FRAME_BYTES);

/// The DevKit V1's figures. The I2C bound and the guard are provisional
/// (BVM28, "I2C: the bound").
pub struct DevKitV1;

const FIRST_BUS: I2cBus = I2cBus {
    bus: ESP32_DEVKIT_V1_I2C_BUSES[0].bus,
    sda: ESP32_DEVKIT_V1_I2C_BUSES[0].sda_pin,
    scl: ESP32_DEVKIT_V1_I2C_BUSES[0].scl_pin,
};

impl BoardPolicy for DevKitV1 {
    const I2C_BUSES: &'static [I2cBus] = &[FIRST_BUS];
    const I2C_MAX_WRITE: usize = ESP32_I2C_MAX_TRANSFER_BYTES;
    const I2C_MAX_READ: usize = ESP32_I2C_MAX_TRANSFER_BYTES;
    const I2C_BOUND_US: u32 = 25_000;
    const I2C_GUARD_MS: u32 = 50;
    const I2C_RECOVERY_BOUND_US: u32 = 5_000;
    const ADC_BITS: u8 = 12;
    const ADC_BOUND_US: u32 = 1_000;
    /// The LEDC's high-speed group.
    const PWM_CHANNELS: u8 = 8;

    /// The GPIO matrix routes any channel to any pin.
    fn pwm_channel(_: u8) -> Option<u8> {
        None
    }
}

/// The released image's backend: the one type the image crate names, and the
/// one `board-vm-targets` is compared against. A step that releases a feature
/// changes a marker here.
pub type DevKitV1Released<L> = LineBackend<L, DevKitV1, Absent, Absent, Absent>;

/// `Esp32Backend`, and each `Present` feature's trait, for one combination of
/// markers. The bounds are what the combination needs of the lines; they are
/// repeated on every impl because each feature trait has `Esp32Backend` as its
/// supertrait.
macro_rules! combination {
    ($i2c:tt $adc:tt $pwm:tt: $($bound:path),+) => {
        impl<L: $($bound +)+> Esp32Backend for LineBackend<L, DevKitV1, $i2c, $adc, $pwm> {
            type I2c = $i2c;
            type Adc = $adc;
            type Pwm = $pwm;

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

        i2c!($i2c $adc $pwm: $($bound),+);
        adc!($i2c $adc $pwm: $($bound),+);
        pwm!($i2c $adc $pwm: $($bound),+);
    };
}

macro_rules! i2c {
    (Absent $($rest:tt)*) => {};
    (Present $adc:tt $pwm:tt: $($bound:path),+) => {
        impl<L: $($bound +)+> Esp32I2cBackend for LineBackend<L, DevKitV1, Present, $adc, $pwm> {
            fn open_i2c(&mut self, bus: u8) -> Result<(), HalError> {
                LineBackend::open_i2c(self, bus)
            }

            fn write_i2c_u8(&mut self, bus: u8, address: u16, byte: u8) -> Result<(), HalError> {
                LineBackend::write_i2c_u8(self, bus, address, byte)
            }

            fn write_i2c(&mut self, bus: u8, address: u16, bytes: &[u8]) -> Result<(), HalError> {
                LineBackend::write_i2c(self, bus, address, bytes)
            }

            fn read_i2c_u8(&mut self, bus: u8, address: u16) -> Result<u8, HalError> {
                LineBackend::read_i2c_u8(self, bus, address)
            }

            fn read_i2c(
                &mut self,
                bus: u8,
                address: u16,
                len: u8,
            ) -> Result<ByteBuffer, HalError> {
                LineBackend::read_i2c(self, bus, address, len)
            }

            fn transfer_i2c(
                &mut self,
                bus: u8,
                address: u16,
                write_bytes: &[u8],
                read_len: u8,
            ) -> Result<ByteBuffer, HalError> {
                LineBackend::transfer_i2c(self, bus, address, write_bytes, read_len)
            }

            fn close_i2c(&mut self, bus: u8) -> Result<(), HalError> {
                LineBackend::close_i2c(self, bus)
            }
        }
    };
}

macro_rules! adc {
    ($i2c:tt Absent $($rest:tt)*) => {};
    ($i2c:tt Present $pwm:tt: $($bound:path),+) => {
        impl<L: $($bound +)+> Esp32AdcBackend for LineBackend<L, DevKitV1, $i2c, Present, $pwm> {
            fn read_adc(&mut self, pin: u8) -> Result<u16, HalError> {
                LineBackend::read_adc(self, pin)
            }
        }
    };
}

macro_rules! pwm {
    ($i2c:tt $adc:tt Absent: $($bound:path),+) => {};
    ($i2c:tt $adc:tt Present: $($bound:path),+) => {
        impl<L: $($bound +)+> Esp32PwmBackend for LineBackend<L, DevKitV1, $i2c, $adc, Present> {
            fn write_pwm(&mut self, pin: u8, duty: u16) -> Result<(), HalError> {
                LineBackend::write_pwm(self, pin, duty)
            }

            fn release_pwm(&mut self, pin: u8) -> Result<(), HalError> {
                LineBackend::release_pwm(self, pin)
            }
        }
    };
}

combination!(Absent Absent Absent: GpioLines, Clock, Watchdog, LinkPoll);
combination!(Present Absent Absent: GpioLines, Clock, Watchdog, LinkPoll, I2cLine, I2cPins, CallGuard);
combination!(Absent Present Absent: GpioLines, Clock, Watchdog, LinkPoll, AdcLine);
combination!(Absent Absent Present: GpioLines, Clock, Watchdog, LinkPoll, PwmLines);
combination!(Present Present Absent: GpioLines, Clock, Watchdog, LinkPoll, I2cLine, I2cPins, CallGuard, AdcLine);
combination!(Present Absent Present: GpioLines, Clock, Watchdog, LinkPoll, I2cLine, I2cPins, CallGuard, PwmLines);
combination!(Absent Present Present: GpioLines, Clock, Watchdog, LinkPoll, AdcLine, PwmLines);
combination!(Present Present Present: GpioLines, Clock, Watchdog, LinkPoll, I2cLine, I2cPins, CallGuard, AdcLine, PwmLines);
