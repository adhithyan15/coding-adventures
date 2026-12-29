//! What the Uno R4 WiFi firmware admits: the firmware and the virtual board
//! both ask these, so this is where each is pinned.

use board_vm_runtime::{GpioMode, HalError, Level};
use board_vm_uno_r4::wifi_firmware;

const MODES: [GpioMode; 4] = [
    GpioMode::Input,
    GpioMode::Output,
    GpioMode::InputPullup,
    GpioMode::InputPulldown,
];

#[test]
fn d0_to_d19_open_in_every_mode_but_pulldown() {
    for pin in 0..=u8::MAX {
        for mode in MODES {
            let expected = match (pin, mode) {
                (20.., _) => Err(HalError::InvalidPin),
                (_, GpioMode::InputPulldown) => Err(HalError::UnsupportedMode),
                _ => Ok(()),
            };
            assert_eq!(wifi_firmware::gpio_configure(pin, mode), expected);
        }
    }
}

#[test]
fn only_an_output_is_written_and_a_read_is_the_sample() {
    for pin in 0..=u8::MAX {
        let listed = pin < 20;
        for is_output in [false, true] {
            let expected = match (listed, is_output) {
                (false, _) => Err(HalError::InvalidPin),
                (true, false) => Err(HalError::UnsupportedMode),
                (true, true) => Ok(()),
            };
            assert_eq!(wifi_firmware::gpio_write(pin, is_output), expected);
        }
        for level in [Level::Low, Level::High] {
            let read = wifi_firmware::gpio_read(pin, || Ok(level));
            let expected = listed.then_some(level).ok_or(HalError::InvalidPin);
            assert_eq!(read, expected);
        }
    }
    assert_eq!(
        wifi_firmware::gpio_read(0, || Err(HalError::BoardFault)),
        Err(HalError::BoardFault)
    );
}

#[test]
fn both_i2c_buses_open() {
    assert_eq!(wifi_firmware::i2c_open(0), Ok(()));
    assert_eq!(wifi_firmware::i2c_open(1), Ok(()));
    for bus in 2..=u8::MAX {
        assert_eq!(wifi_firmware::i2c_open(bus), Err(HalError::InvalidPin));
    }
}

#[test]
fn a_failed_wire_call_is_unsupported_mode() {
    assert_eq!(wifi_firmware::wire_result(true), Ok(()));
    assert_eq!(
        wifi_firmware::wire_result(false),
        Err(HalError::UnsupportedMode)
    );
}
