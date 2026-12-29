//! The DevKit V1 as an image will build it: `Esp32Board` over `LineBackend`
//! over lines, here recording fakes.

use board_vm_esp32::{
    Absent, DevKitV1, DevKitV1Released, Esp32Board, Present, ESP32_DEVKIT_V1_DIGITAL_PINS,
};
use board_vm_line_backend::fake::{Failure, FakeLines};
use board_vm_line_backend::LineBackend;
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level};

type All = LineBackend<FakeLines, DevKitV1, Present, Present, Present>;

fn board() -> Esp32Board<All> {
    Esp32Board::devkit_v1(All::new(FakeLines::new()))
}

/// Each combination of markers gives a board with exactly those features.
#[test]
fn the_markers_decide_the_features() {
    macro_rules! features {
        ($i2c:ty, $adc:ty, $pwm:ty) => {
            <Esp32Board<LineBackend<FakeLines, DevKitV1, $i2c, $adc, $pwm>> as BoardHal>::FEATURES
        };
    }
    use board_vm_ir::Feature;
    for (set, i2c, adc, pwm) in [
        (features!(Absent, Absent, Absent), false, false, false),
        (features!(Present, Absent, Absent), true, false, false),
        (features!(Absent, Present, Absent), false, true, false),
        (features!(Absent, Absent, Present), false, false, true),
        (features!(Present, Present, Absent), true, true, false),
        (features!(Present, Absent, Present), true, false, true),
        (features!(Absent, Present, Present), false, true, true),
        (features!(Present, Present, Present), true, true, true),
    ] {
        assert_eq!(set.contains(Feature::I2c), i2c);
        assert_eq!(set.contains(Feature::Adc), adc);
        assert_eq!(set.contains(Feature::Pwm), pwm);
    }
}

#[test]
fn the_released_image_is_gpio_and_time_only() {
    let mut board = Esp32Board::devkit_v1(DevKitV1Released::<FakeLines>::new(FakeLines::new()));
    let token = board.gpio_open(2, GpioMode::Output).unwrap();
    board.gpio_write(token, Level::High).unwrap();
    board.sleep_ms(5).unwrap();
    assert_eq!(board.i2c_open(0), Err(HalError::UnsupportedMode));
    assert_eq!(board.adc_read(32), Err(HalError::UnsupportedMode));
    assert_eq!(board.pwm_write(4, 1), Err(HalError::UnsupportedMode));
}

/// A board with everything in use is stopped: nothing stays driven, and no
/// channel or bus is left taken.
#[test]
fn a_fault_stop_leaves_nothing_driven() {
    let mut board = board();
    let pin = board.gpio_open(4, GpioMode::Output).unwrap();
    board.gpio_write(pin, Level::High).unwrap();
    board.pwm_write(13, 100).unwrap();
    let bus = board.i2c_open(0).unwrap();
    board.i2c_write_u8(bus, 0x76, 0xd0).unwrap();
    board.adc_read(32).unwrap();

    assert!(board.fault_stop());
    let lines = board.backend().lines();
    assert!(lines.driven.is_empty() && lines.pwm.is_empty());
    assert!(lines.i2c_enabled.is_empty() && !lines.guard_armed);
}

#[test]
fn a_fault_stop_tries_everything_when_releases_fail_and_recovers() {
    for line in ["disconnect", "disable", "pwm_detach"] {
        let mut board = board();
        let pin = board.gpio_open(4, GpioMode::Output).unwrap();
        board.gpio_write(pin, Level::High).unwrap();
        board.pwm_write(13, 100).unwrap();
        board.i2c_open(0).unwrap();
        board
            .backend_mut()
            .lines_mut()
            .failing
            .insert(line, Failure::Refused);
        assert!(!board.fault_stop(), "{line}");
        assert!(board.backend().lines().faults_given > 0);
        board.backend_mut().lines_mut().failing.clear();
        assert!(board.fault_stop());
        let lines = board.backend().lines();
        assert!(lines.driven.is_empty() && lines.pwm.is_empty(), "{line}");
        assert!(lines.i2c_enabled.is_empty(), "{line}");
    }
}

/// Every pin the table offers, in every mode it offers, ends undriven.
#[test]
fn every_offered_mode_of_every_pin_opens_and_releases() {
    let mut board = board();
    for pin in ESP32_DEVKIT_V1_DIGITAL_PINS {
        for mode in [
            GpioMode::Input,
            GpioMode::Output,
            GpioMode::InputPullup,
            GpioMode::InputPulldown,
        ] {
            if !pin.supports_mode(mode) {
                continue;
            }
            let token = board.gpio_open(u16::from(pin.gpio), mode).unwrap();
            if mode == GpioMode::Output {
                board.gpio_write(token, Level::High).unwrap();
            } else {
                board.gpio_read(token).unwrap();
            }
            board.gpio_close(token).unwrap();
            assert!(board.backend().lines().driven.is_empty(), "{}", pin.gpio);
        }
    }
}
