//! The DevKit V1 as an image will build it: `Esp32Board` over `LineBackend`
//! over lines, here recording fakes.

use board_vm_esp32::{
    devkit_v1_device, Absent, DevKitV1, DevKitV1Released, Esp32Board, Present,
    ESP32_DEVKIT_V1_DIGITAL_PINS,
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

/// All eight combinations: each operation works when its marker is `Present`
/// and is refused when `Absent`, and the device describes itself to match.
#[test]
fn every_combination_of_markers_does_what_it_says() {
    macro_rules! check {
        ($i2c:ty, $adc:ty, $pwm:ty, $i2c_on:literal, $adc_on:literal, $pwm_on:literal) => {{
            type Backend = LineBackend<FakeLines, DevKitV1, $i2c, $adc, $pwm>;
            let refused = Err(HalError::UnsupportedMode);
            let mut board = Esp32Board::devkit_v1(Backend::new(FakeLines::new()));
            assert_eq!(board.target().board_id, "esp32-devkit-v1");

            let pin = board.gpio_open(4, GpioMode::Output).unwrap();
            board.gpio_write(pin, Level::High).unwrap();
            assert_eq!(board.gpio_read(pin), Ok(Level::High));
            board.gpio_close(pin).unwrap();
            board.sleep_ms(3).unwrap();
            assert_eq!(board.now_ms(), 3);

            match board.i2c_open(0) {
                Ok(bus) => {
                    assert!($i2c_on);
                    board.i2c_write_u8(bus, 0x76, 1).unwrap();
                    board.i2c_write(bus, 0x76, &[1, 2]).unwrap();
                    board.i2c_read_u8(bus, 0x76).unwrap();
                    assert_eq!(board.i2c_read(bus, 0x76, 2).unwrap().as_slice().len(), 2);
                    let answer = board.i2c_transfer(bus, 0x76, &[1], 1).unwrap();
                    assert_eq!(answer.as_slice().len(), 1);
                    board.i2c_close(bus).unwrap();
                }
                Err(error) => assert!(!$i2c_on && error == HalError::UnsupportedMode),
            }
            assert_eq!(
                board.adc_read(32),
                if $adc_on { Ok(0) } else { refused.map(|()| 0) }
            );
            assert_eq!(
                board.pwm_write(4, 1),
                if $pwm_on { Ok(()) } else { refused }
            );
            board.pwm_release(4).unwrap();
            assert!(board.fault_stop());
            assert!(board.backend().lines().driven.is_empty());

            let device = devkit_v1_device(Backend::new(FakeLines::new()), 7);
            device.descriptor().capabilities.len()
        }};
    }
    let counts = [
        check!(Absent, Absent, Absent, false, false, false),
        check!(Present, Absent, Absent, true, false, false),
        check!(Absent, Present, Absent, false, true, false),
        check!(Absent, Absent, Present, false, false, true),
        check!(Present, Present, Absent, true, true, false),
        check!(Present, Absent, Present, true, false, true),
        check!(Absent, Present, Present, false, true, true),
        check!(Present, Present, Present, true, true, true),
    ];
    // Each feature adds its own capabilities, the same number wherever it is.
    let [none, i2c, adc, pwm, i2c_adc, i2c_pwm, adc_pwm, all] = counts;
    assert!(i2c > none && adc > none && pwm > none);
    assert_eq!(i2c_adc - none, (i2c - none) + (adc - none));
    assert_eq!(i2c_pwm - none, (i2c - none) + (pwm - none));
    assert_eq!(adc_pwm - none, (adc - none) + (pwm - none));
    assert_eq!(all - none, (i2c - none) + (adc - none) + (pwm - none));
}

#[test]
fn gpio_cannot_take_a_pin_pwm_holds() {
    let mut board = board();
    board.pwm_write(4, 100).unwrap();
    assert_eq!(
        board.gpio_open(4, GpioMode::Output),
        Err(HalError::ResourceBusy)
    );
    // The refusal disturbed nothing.
    assert_eq!(board.backend().lines().pwm.get(&0), Some(&4));
    assert!(board.backend().lines().driven.contains(&4));

    // A fault stop still takes everything back, and the pin is free again.
    assert!(board.fault_stop());
    assert!(board.backend().lines().driven.is_empty());
    let pin = board.gpio_open(4, GpioMode::Output).unwrap();
    board.gpio_close(pin).unwrap();
}
