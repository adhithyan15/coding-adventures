//! # The Pico port's release contract (BVM22, "Run-time faults and release")
//!
//! | call                         | what the backend must see                        |
//! |------------------------------|--------------------------------------------------|
//! | `gpio_close(token)`          | the pin released (covered for every token by P12) |
//! | `gpio_open` whose configure fails | the pin released, then the error             |
//! | `fault_stop()` on a Pico     | every pin in the table released                  |
//! | `fault_stop()` on a Pico W   | the same, except GP23 to GP25 (the wireless chip) |
//! | a run that ends              | every pin it opened released before the report   |

use board_vm_ir::{encode_op, Op, CAP_GPIO_OPEN, CAP_GPIO_WRITE};
use board_vm_pico::{PicoBackend, PicoBoard, PICO_DIGITAL_PINS, PICO_W_WIRELESS_PINS};
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level, Runtime, RuntimeErrorKind};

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

impl PicoBackend for Recorder {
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

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        Ok(self.now_ms())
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
    let mut board = PicoBoard::pico(Recorder {
        fail_configure: true,
        ..Recorder::default()
    });
    assert_eq!(
        board.gpio_open(25, GpioMode::Output),
        Err(HalError::ResourceBusy)
    );
    assert_eq!(
        board.backend().touches,
        [Touch::Configure(25), Touch::Release(25)]
    );
}

#[test]
fn fault_stop_undrives_every_pin_but_the_pico_w_wireless_lines() {
    let every: Vec<Touch> = PICO_DIGITAL_PINS
        .iter()
        .map(|d| Touch::Release(d.gpio))
        .collect();
    let mut pico = PicoBoard::pico(Recorder::default());
    assert!(pico.fault_stop(), "every release succeeded");
    assert_eq!(pico.backend().touches, every);

    let mut pico_w = PicoBoard::pico_w(Recorder::default());
    pico_w.fault_stop();
    // The Pico W's table gives the wireless lines no mode; the fault-stop
    // hook undrives only pins with one.
    let expected: Vec<Touch> = PICO_DIGITAL_PINS
        .iter()
        .filter(|d| !PICO_W_WIRELESS_PINS.contains(&d.gpio))
        .map(|d| Touch::Release(d.gpio))
        .collect();
    assert_eq!(pico_w.backend().touches, expected);
    assert_eq!(expected.len(), every.len() - 3);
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
        Op::PushU16(25),
        Op::PushU8(1),
        Op::CallU16(CAP_GPIO_OPEN),
        Op::PushTrue,
        Op::CallU16(CAP_GPIO_WRITE),
        Op::Halt,
    ]);
    for fail_write in [false, true] {
        let board = PicoBoard::pico(Recorder {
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
            [Touch::Configure(25), Touch::Write(25), Touch::Release(25)],
            "fail_write {fail_write}"
        );
    }
}

/// The release contract (`BoardHal`'s docs): releasing what this board never
/// opened or drove is `Ok`.
#[test]
fn releasing_what_was_never_opened_succeeds() {
    for mut board in [
        PicoBoard::pico(Recorder::default()),
        PicoBoard::pico_w(Recorder::default()),
    ] {
        for pin in 0..=u16::from(u8::MAX) {
            assert_eq!(board.pwm_release(pin), Ok(()), "pwm {pin}");
            assert_eq!(board.dac_release(pin), Ok(()), "dac {pin}");
        }
        assert_eq!(board.led_matrix_release(), Ok(()));
        for token in [0, 1, u32::MAX] {
            assert_eq!(board.i2c_close(token), Ok(()));
            assert_eq!(board.spi_close(token), Ok(()));
            assert_eq!(board.uart_close(token), Ok(()));
            assert_eq!(board.can_close(token), Ok(()));
        }
        for gpio in 0..29u32 {
            assert_eq!(board.gpio_close(gpio), Ok(()), "GP{gpio}");
        }
    }
}

/// A failing open whose own release fails too may leave its pin driven with
/// no token to record it: the HAL runs its fault-stop hook (every pin with a
/// mode) and answers `BoardFault`.
#[test]
fn a_failing_open_whose_release_fails_stops_every_pin() {
    let mut stopped = PicoBoard::pico(Recorder::default());
    stopped.fault_stop();
    // A hook whose releases fail still tries them all, and says so.
    let mut failing = PicoBoard::pico(Recorder {
        fail_release: true,
        ..Recorder::default()
    });
    assert!(!failing.fault_stop());
    assert_eq!(failing.backend().touches, stopped.backend().touches);
    let mut board = PicoBoard::pico(Recorder {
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
