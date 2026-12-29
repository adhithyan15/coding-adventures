//! # The pin tables, written out a second time (BVM28, "The Pico, in brief")
//!
//! P12 reads the table to know what to expect, and `board-vm-targets` derives
//! its tables from this one, so neither can see a wrong row. This test states
//! the tables as literal pin numbers and compares.

use board_vm_pico::{
    is_valid_digital_pin, DigitalPinDescriptor, PICO_DIGITAL_PINS, PICO_W_DIGITAL_PINS,
};
use board_vm_runtime::GpioMode;

fn pins_where(
    table: &[DigitalPinDescriptor],
    has: impl Fn(&DigitalPinDescriptor) -> bool,
) -> Vec<u8> {
    let mut pins: Vec<u8> = table
        .iter()
        .filter(|descriptor| has(descriptor))
        .map(|descriptor| descriptor.gpio)
        .collect();
    pins.sort_unstable();
    pins
}

/// GP0 to GP28; GP29 has no row.
const ALL: [u8; 29] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
    26, 27, 28,
];
/// The Pico W's: without GP23 to GP25, its lines to the wireless chip.
const ALL_BUT_WIRELESS: [u8; 26] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 26, 27, 28,
];
const ADC: [u8; 3] = [26, 27, 28];

#[test]
fn every_use_is_offered_on_exactly_the_specs_pins() {
    for (name, table, usable) in [
        ("Pico", &PICO_DIGITAL_PINS, &ALL[..]),
        ("Pico W", &PICO_W_DIGITAL_PINS, &ALL_BUT_WIRELESS[..]),
    ] {
        assert_eq!(pins_where(table, |_| true), ALL, "{name} rows");
        assert_eq!(pins_where(table, |p| p.supports_input), usable, "{name}");
        assert_eq!(pins_where(table, |p| p.supports_output), usable, "{name}");
        assert_eq!(pins_where(table, |p| p.supports_pullup), usable, "{name}");
        assert_eq!(pins_where(table, |p| p.supports_pulldown), usable, "{name}");
        assert_eq!(pins_where(table, |p| p.supports_pwm), usable, "{name}");
        assert_eq!(pins_where(table, |p| p.supports_adc), ADC, "{name} ADC");
        assert_eq!(pins_where(table, |p| p.has_mode()), usable, "{name}");
    }
}

#[test]
fn the_validity_helper_agrees_with_the_picos_table() {
    for pin in 0..=u16::from(u8::MAX) {
        for mode in [
            GpioMode::Input,
            GpioMode::Output,
            GpioMode::InputPullup,
            GpioMode::InputPulldown,
        ] {
            assert_eq!(is_valid_digital_pin(pin, mode), pin <= 28);
        }
    }
}
