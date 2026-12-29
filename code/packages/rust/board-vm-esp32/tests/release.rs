//! # The ESP32 port's release contract (BVM22, "Run-time faults and release")
//!
//! | call                         | what the backend must see                        |
//! |------------------------------|--------------------------------------------------|
//! | `gpio_close(token)`          | the pin released (covered for every token by P12) |
//! | `gpio_open` whose configure fails | the pin released, then the error             |
//! | `fault_stop()`               | every pin with a mode released; UART0's transport |
//! |                              | pins and the flash pins (no mode) untouched      |
//! | `gpio_open` of a transport pin | refused, the backend never told                |
//! | any release of what was never opened | `Ok`                                     |
//! | a run that ends              | every pin it opened released before the report   |

use board_vm_esp32::{
    Absent, Esp32Backend, Esp32Board, ESP32_DEVKIT_V1_DIGITAL_PINS, ESP32_DEVKIT_V1_TRANSPORT_PINS,
};
use board_vm_ir::{encode_op, Op, CAP_GPIO_OPEN, CAP_GPIO_WRITE};
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level, Runtime, RuntimeErrorKind};

const MODES: [GpioMode; 4] = [
    GpioMode::Input,
    GpioMode::Output,
    GpioMode::InputPullup,
    GpioMode::InputPulldown,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Touch {
    Configure(u8),
    Write(u8),
    Release(u8),
}

/// A backend that records every call and fails `configure_gpio` or
/// `write_gpio` on request.
#[derive(Default)]
struct Recorder {
    touches: Vec<Touch>,
    fail_configure: bool,
    fail_write: bool,
    /// Every `release_gpio` fails (after being recorded).
    fail_release: bool,
}

impl Esp32Backend for Recorder {
    type I2c = Absent;
    type Adc = Absent;
    type Pwm = Absent;

    fn configure_gpio(&mut self, pin: u8, _mode: GpioMode) -> Result<(), HalError> {
        self.touches.push(Touch::Configure(pin));
        if self.fail_configure {
            // Not BoardFault: a failed open whose release succeeds returns
            // the open's own error, which must be told apart from the
            // BoardFault a failed release turns it into.
            Err(HalError::ResourceBusy)
        } else {
            Ok(())
        }
    }
    fn write_gpio(&mut self, pin: u8, _level: Level) -> Result<(), HalError> {
        self.touches.push(Touch::Write(pin));
        if self.fail_write {
            Err(HalError::BoardFault)
        } else {
            Ok(())
        }
    }
    fn read_gpio(&mut self, _pin: u8) -> Result<Level, HalError> {
        Ok(Level::Low)
    }
    fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn now_ms(&self) -> u32 {
        0
    }
    fn release_gpio(&mut self, pin: u8) -> Result<(), HalError> {
        self.touches.push(Touch::Release(pin));
        if self.fail_release {
            Err(HalError::BoardFault)
        } else {
            Ok(())
        }
    }
}

#[test]
fn a_failing_open_releases_the_pin_it_configured() {
    let mut board = Esp32Board::devkit_v1(Recorder {
        fail_configure: true,
        ..Recorder::default()
    });
    assert_eq!(
        board.gpio_open(2, GpioMode::Output),
        Err(HalError::ResourceBusy)
    );
    assert_eq!(
        board.backend().touches,
        [Touch::Configure(2), Touch::Release(2)]
    );
}

#[test]
fn fault_stop_undrives_every_pin_with_a_mode_except_the_transport() {
    let mut board = Esp32Board::devkit_v1(Recorder::default());
    assert!(board.fault_stop(), "every release succeeded");
    let expected: Vec<Touch> = ESP32_DEVKIT_V1_DIGITAL_PINS
        .iter()
        .filter(|d| d.supports_input || d.supports_output || d.supports_adc)
        .filter(|d| !ESP32_DEVKIT_V1_TRANSPORT_PINS.contains(&d.gpio))
        .map(|d| Touch::Release(d.gpio))
        .collect();
    assert_eq!(board.backend().touches, expected);
    // Neither the console's pins, the flash pins (6 to 11) nor the strapping
    // pins other than the LED's: none of them has a mode.
    for untouched in [0, 1, 3, 5, 6, 7, 8, 9, 10, 11, 12, 15] {
        assert!(!board.backend().touches.contains(&Touch::Release(untouched)));
    }
    assert_eq!(expected.len(), 20, "{expected:?}");
}

fn assemble(ops: &[Op]) -> Vec<u8> {
    let mut code = Vec::new();
    for &op in ops {
        let mut buffer = [0u8; 8];
        let len = encode_op(op, &mut buffer).unwrap();
        code.extend_from_slice(&buffer[..len]);
    }
    code
}

#[test]
fn a_run_that_halts_or_faults_leaves_no_pin_driven() {
    let code = assemble(&[
        Op::PushU16(2),
        Op::PushU8(1),
        Op::CallU16(CAP_GPIO_OPEN),
        Op::PushTrue,
        Op::CallU16(CAP_GPIO_WRITE),
        Op::Halt,
    ]);
    for fail_write in [false, true] {
        let board = Esp32Board::devkit_v1(Recorder {
            fail_write,
            ..Recorder::default()
        });
        let mut runtime: Runtime<_, 8, 4> = Runtime::new(board);
        let result = runtime.run_code(&code, 100);
        if fail_write {
            assert_eq!(result.unwrap_err().kind, RuntimeErrorKind::BoardFault);
        } else {
            assert_eq!(result.unwrap().open_handles, 0);
        }
        assert_eq!(
            runtime.hal().backend().touches,
            [Touch::Configure(2), Touch::Write(2), Touch::Release(2)],
            "fail_write {fail_write}"
        );
    }
}

/// BVM22, "Transport pins have no mode": UART0 is the live image's link, so
/// no program may open its pins in any mode.
#[test]
fn the_transport_pins_cannot_be_opened() {
    for pin in ESP32_DEVKIT_V1_TRANSPORT_PINS {
        for mode in MODES {
            let mut board = Esp32Board::devkit_v1(Recorder::default());
            assert_eq!(
                board.gpio_open(u16::from(pin), mode),
                Err(HalError::UnsupportedMode),
                "GPIO{pin} {mode:?}"
            );
            assert!(board.backend().touches.is_empty(), "GPIO{pin} {mode:?}");
        }
    }
}

/// The release contract (`BoardHal`'s docs): releasing what this board never
/// opened or drove is `Ok`. A release that failed instead would leave the
/// runtime refusing runs until a power cycle.
#[test]
fn releasing_what_was_never_opened_succeeds() {
    let mut board = Esp32Board::devkit_v1(Recorder::default());
    for pin in 0..=u16::from(u8::MAX) {
        assert_eq!(board.pwm_release(pin), Ok(()), "pwm {pin}");
        assert_eq!(board.dac_release(pin), Ok(()), "dac {pin}");
    }
    assert_eq!(board.led_matrix_release(), Ok(()));
    // Bus 0 is the only I2C bus. A token that names no bus is refused, as a
    // token that names no pin is (P12).
    assert_eq!(board.i2c_close(0), Ok(()));
    for token in [1, 2, u32::from(u16::MAX), u32::MAX] {
        assert_eq!(
            board.i2c_close(token),
            Err(HalError::InvalidPin),
            "i2c {token}"
        );
    }
    for token in [0, 1, 2, u32::from(u16::MAX), u32::MAX] {
        assert_eq!(board.spi_close(token), Ok(()), "spi {token}");
        assert_eq!(board.uart_close(token), Ok(()), "uart {token}");
        assert_eq!(board.can_close(token), Ok(()), "can {token}");
    }
    // A GPIO token is a pin: closing one never opened undrives it, Ok.
    for descriptor in ESP32_DEVKIT_V1_DIGITAL_PINS {
        assert_eq!(board.gpio_close(u32::from(descriptor.gpio)), Ok(()));
    }
}

/// A failing open whose own release fails too may leave its pin driven with
/// no token to record it: the HAL runs its fault-stop hook (every pin with a
/// mode) and answers `BoardFault`.
#[test]
fn a_failing_open_whose_release_fails_stops_every_pin() {
    let mut stopped = Esp32Board::devkit_v1(Recorder::default());
    stopped.fault_stop();
    // A hook whose releases fail still tries them all, and says so.
    let mut failing = Esp32Board::devkit_v1(Recorder {
        fail_release: true,
        ..Recorder::default()
    });
    assert!(!failing.fault_stop());
    assert_eq!(failing.backend().touches, stopped.backend().touches);
    let mut board = Esp32Board::devkit_v1(Recorder {
        fail_configure: true,
        fail_release: true,
        ..Recorder::default()
    });
    assert_eq!(
        board.gpio_open(2, GpioMode::Output),
        Err(HalError::BoardFault)
    );
    let mut expected = vec![Touch::Configure(2), Touch::Release(2)];
    expected.extend(stopped.backend().touches.iter().copied());
    assert_eq!(board.backend().touches, expected);
    assert!(expected.len() > 20);
}
