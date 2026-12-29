//! What the Uno R4 WiFi firmware admits beyond the pin tables: the firmware
//! and the virtual board both ask these, so this is where each is pinned.

use board_vm_runtime::{GpioMode, HalError, Level};
use board_vm_uno_r4::wifi_firmware;

const MODES: [GpioMode; 4] = [
    GpioMode::Input,
    GpioMode::Output,
    GpioMode::InputPullup,
    GpioMode::InputPulldown,
];

#[test]
fn only_d13_opens_and_only_as_an_output() {
    for pin in 0..=u8::MAX {
        for mode in MODES {
            let expected = if pin == 13 && mode == GpioMode::Output {
                Ok(())
            } else {
                Err(HalError::UnsupportedMode)
            };
            assert_eq!(wifi_firmware::gpio_configure(pin, mode), expected);
        }
    }
}

#[test]
fn d13_reads_low_without_being_sampled() {
    for pin in 0..=u8::MAX {
        let expected = (pin == 13).then_some(()).ok_or(HalError::InvalidPin);
        assert_eq!(wifi_firmware::gpio_write(pin), expected);
        let read = wifi_firmware::gpio_read(pin, || unreachable!("not sampled"));
        assert_eq!(read, expected.map(|()| Level::Low));
    }
}

#[test]
fn only_the_header_i2c_bus_opens() {
    assert_eq!(wifi_firmware::i2c_open(0), Ok(()));
    assert_eq!(wifi_firmware::i2c_open(1), Err(HalError::UnsupportedMode));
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
