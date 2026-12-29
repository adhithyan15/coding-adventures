//! Whether a program on a profile could ever reach a bus or a pin.
//!
//! A scenario that wires something no program can touch would load and then
//! do nothing, which reads as a test that passed. So it is refused, and the
//! question is put to the profile's **own HAL adapter**, the one a program's
//! call goes through: when a firmware widens (`wifi_firmware`, issue #24247),
//! the scenarios that load widen with it and nothing here changes.
//!
//! The HAL is built afresh over fake hardware of its own, asked, and thrown
//! away.

use std::fmt;

use board_vm_esp32::Esp32Board;
use board_vm_fake_peripherals::{AnalogShape, AnalogSource, FaultPlan, Input};
use board_vm_pico::PicoBoard;
use board_vm_runtime::{BoardHal, GpioMode};
use board_vm_uno_r4::UnoR4Board;

use crate::backend::Backend;
use crate::{BusConfig, Profile, SharedClock};

/// Something a scenario wires to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Use {
    I2c(u8),
    /// A pin opened as an input, with or without a pull.
    Input(u16),
    /// A pin opened any way at all.
    Gpio(u16),
    Adc(u16),
}

impl fmt::Display for Use {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Use::I2c(bus) => write!(out, "I2C bus {bus}"),
            Use::Input(pin) => write!(out, "pin {pin} as an input"),
            Use::Gpio(pin) => write!(out, "pin {pin} as GPIO"),
            Use::Adc(pin) => write!(out, "pin {pin} as ADC"),
        }
    }
}

const INPUTS: [GpioMode; 3] = [
    GpioMode::Input,
    GpioMode::InputPullup,
    GpioMode::InputPulldown,
];

pub(crate) fn admits(profile: Profile, what: Use) -> bool {
    // Each mode is tried on a board of its own: an opened pin stays owned.
    let tried = |mode| on_a_fresh_board(profile, what, mode);
    match what {
        // The mode says nothing about a bus or a conversion.
        Use::I2c(_) | Use::Adc(_) => tried(GpioMode::Input),
        Use::Input(_) => INPUTS.into_iter().any(tried),
        Use::Gpio(_) => INPUTS.into_iter().chain([GpioMode::Output]).any(tried),
    }
}

fn on_a_fresh_board(profile: Profile, what: Use, mode: GpioMode) -> bool {
    let mut backend = Backend::new(SharedClock::default(), BusConfig::default(), 0);
    if let Use::Adc(pin) = what {
        // A floating pin answers no conversion, so give it a source.
        let source = AnalogSource::new(AnalogShape::Constant(0), 0);
        let _ = backend
            .bus()
            .connect(pin, Input::Analog(source), FaultPlan::new());
    }
    match profile {
        Profile::UnoR4Wifi => ask(UnoR4Board::wifi(backend), what, mode),
        Profile::Esp32 => ask(Esp32Board::devkit_v1(backend), what, mode),
        Profile::Pico => ask(PicoBoard::pico(backend), what, mode),
        Profile::PicoW => ask(PicoBoard::pico_w(backend), what, mode),
    }
}

fn ask(mut hal: impl BoardHal, what: Use, mode: GpioMode) -> bool {
    match what {
        Use::I2c(bus) => hal.i2c_open(bus.into()).is_ok(),
        Use::Adc(pin) => hal.adc_read(pin).is_ok(),
        Use::Input(pin) | Use::Gpio(pin) => hal.gpio_open(pin, mode).is_ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_profile_admits_what_its_hal_opens() {
        let uno = |what| admits(Profile::UnoR4Wifi, what);
        assert!(uno(Use::I2c(0)) && uno(Use::Gpio(13)) && uno(Use::Adc(14)));
        for refused in [Use::I2c(1), Use::Input(13), Use::Gpio(2), Use::Adc(13)] {
            assert!(!uno(refused), "{refused}");
        }
        for profile in [Profile::Esp32, Profile::Pico, Profile::PicoW] {
            assert!(admits(profile, Use::Input(4)), "{profile:?}");
            assert!(admits(profile, Use::Gpio(4)), "{profile:?}");
            assert!(!admits(profile, Use::I2c(0)), "{profile:?}");
            assert!(!admits(profile, Use::Adc(4)), "{profile:?}");
        }
    }
}
