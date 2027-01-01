//! # The pin table, written out a second time (BVM28, "Pin table")
//!
//! P12 reads the table to know what to expect, and `board-vm-targets` derives
//! its table from this one, so neither can see a wrong row. This test states
//! the spec's table as literal pin numbers and compares. A change to a pin
//! has to be made here too, on purpose.

use board_vm_esp32::{DigitalPinDescriptor, ESP32_DEVKIT_V1_DIGITAL_PINS};

fn pins_where(has: impl Fn(&DigitalPinDescriptor) -> bool) -> Vec<u8> {
    let mut pins: Vec<u8> = ESP32_DEVKIT_V1_DIGITAL_PINS
        .iter()
        .filter(|descriptor| has(descriptor))
        .map(|descriptor| descriptor.gpio)
        .collect();
    pins.sort_unstable();
    pins
}

const OUTPUTS: [u8; 16] = [2, 4, 13, 14, 16, 17, 18, 19, 21, 22, 23, 25, 26, 27, 32, 33];
/// Also exactly the pins with internal pulls, plus 34 and 35, which have none.
const PULLED: [u8; 15] = [4, 13, 14, 16, 17, 18, 19, 21, 22, 23, 25, 26, 27, 32, 33];
const INPUTS: [u8; 17] = [
    4, 13, 14, 16, 17, 18, 19, 21, 22, 23, 25, 26, 27, 32, 33, 34, 35,
];
/// ADC1 only.
const ADC: [u8; 6] = [32, 33, 34, 35, 36, 39];
/// Strapping pins, UART0 and the flash pins the table lists.
const NO_USE: [u8; 10] = [0, 1, 3, 5, 6, 7, 8, 11, 12, 15];
const STRAPPING: [u8; 5] = [0, 2, 5, 12, 15];
const TOUCH: [u8; 6] = [4, 13, 14, 27, 32, 33];

#[test]
fn every_use_is_offered_on_exactly_the_specs_pins() {
    assert_eq!(pins_where(|p| p.supports_output), OUTPUTS, "output");
    assert_eq!(pins_where(|p| p.supports_input), INPUTS, "input");
    assert_eq!(pins_where(|p| p.supports_pullup), PULLED, "pull-up");
    assert_eq!(pins_where(|p| p.supports_pulldown), PULLED, "pull-down");
    assert_eq!(pins_where(|p| p.supports_adc), ADC, "ADC");
    assert_eq!(pins_where(|p| p.supports_pwm), OUTPUTS, "PWM");
    assert_eq!(pins_where(|p| !p.has_use()), NO_USE, "no use");
    assert_eq!(pins_where(|p| p.boot_strap), STRAPPING, "strapping");
    assert_eq!(pins_where(|p| p.supports_touch), TOUCH, "touch");
}

/// Which pins the table has a row for at all. GPIO9 and 10 (flash), 20, 24,
/// 28 to 31, 37 and 38 have none, so they are `InvalidPin`.
#[test]
fn the_table_has_one_row_for_each_of_the_specs_pins() {
    let mut listed: Vec<u8> = [&OUTPUTS[..], &[34, 35, 36, 39], &NO_USE[..]].concat();
    listed.sort_unstable();
    assert_eq!(pins_where(|_| true), listed);
}

#[test]
fn the_validity_helper_agrees_with_the_table() {
    use board_vm_esp32::is_valid_digital_pin;
    use board_vm_runtime::GpioMode;
    for pin in 0..=u16::from(u8::MAX) {
        let listed = |pins: &[u8]| pins.iter().any(|&gpio| u16::from(gpio) == pin);
        assert_eq!(
            is_valid_digital_pin(pin, GpioMode::Output),
            listed(&OUTPUTS)
        );
        assert_eq!(is_valid_digital_pin(pin, GpioMode::Input), listed(&INPUTS));
        for pull in [GpioMode::InputPullup, GpioMode::InputPulldown] {
            assert_eq!(is_valid_digital_pin(pin, pull), listed(&PULLED));
        }
    }
}
