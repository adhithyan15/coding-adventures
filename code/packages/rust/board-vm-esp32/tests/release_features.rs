//! # Releases of I2C and PWM (BVM22, "Run-time faults and release")
//!
//! `release.rs` covers GPIO. Here the backend has every feature, and can be
//! told to fail one call. Each fault is shown three ways: it happened, the
//! board handled it, and the board works again.
//!
//! | fault                                   | the board must                      |
//! |-----------------------------------------|-------------------------------------|
//! | an I2C open fails                       | close the bus, return the error     |
//! | ... and the close fails too             | stop everything, `BoardFault`       |
//! | a PWM channel's release fails           | still release the rest, say `false` |
//! | a program opens a line under an open bus | refuse it, then release both        |

use board_vm_esp32::{
    Esp32AdcBackend, Esp32Backend, Esp32Board, Esp32I2cBackend, Esp32PwmBackend, Present,
    ESP32_DEVKIT_V1_DIGITAL_PINS,
};
use board_vm_ir::{encode_op, Op, CAP_GPIO_OPEN, CAP_I2C_OPEN};
use board_vm_runtime::{BoardHal, ByteBuffer, GpioMode, HalError, Level, Runtime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Touch {
    Configure(u8),
    Release(u8),
    ReleasePwm(u8),
    Open,
    Close,
}

/// The faults are one-shot, so the call after them shows recovery.
#[derive(Default)]
struct Chip {
    touches: Vec<Touch>,
    fail_open: bool,
    fail_close: bool,
    fail_release_pwm: bool,
}

impl Esp32Backend for Chip {
    type I2c = Present;
    type Adc = Present;
    type Pwm = Present;

    fn configure_gpio(&mut self, pin: u8, _: GpioMode) -> Result<(), HalError> {
        self.touches.push(Touch::Configure(pin));
        Ok(())
    }
    fn write_gpio(&mut self, _: u8, _: Level) -> Result<(), HalError> {
        Ok(())
    }
    fn read_gpio(&mut self, _: u8) -> Result<Level, HalError> {
        Ok(Level::Low)
    }
    fn sleep_ms(&mut self, _: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn now_ms(&self) -> u32 {
        0
    }
    fn release_gpio(&mut self, pin: u8) -> Result<(), HalError> {
        self.touches.push(Touch::Release(pin));
        Ok(())
    }
}

impl Esp32PwmBackend for Chip {
    fn write_pwm(&mut self, _: u8, _: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn release_pwm(&mut self, pin: u8) -> Result<(), HalError> {
        self.touches.push(Touch::ReleasePwm(pin));
        if core::mem::take(&mut self.fail_release_pwm) {
            return Err(HalError::BoardFault);
        }
        Ok(())
    }
}

impl Esp32AdcBackend for Chip {
    fn read_adc(&mut self, _: u8) -> Result<u16, HalError> {
        Ok(0)
    }
}

impl Esp32I2cBackend for Chip {
    fn open_i2c(&mut self, _: u8) -> Result<(), HalError> {
        self.touches.push(Touch::Open);
        if core::mem::take(&mut self.fail_open) {
            return Err(HalError::ResourceBusy);
        }
        Ok(())
    }
    fn write_i2c_u8(&mut self, _: u8, _: u16, _: u8) -> Result<(), HalError> {
        Ok(())
    }
    fn write_i2c(&mut self, _: u8, _: u16, _: &[u8]) -> Result<(), HalError> {
        Ok(())
    }
    fn read_i2c_u8(&mut self, _: u8, _: u16) -> Result<u8, HalError> {
        Ok(0)
    }
    fn read_i2c(&mut self, _: u8, _: u16, _: u8) -> Result<ByteBuffer, HalError> {
        Ok(ByteBuffer::empty())
    }
    fn transfer_i2c(&mut self, _: u8, _: u16, _: &[u8], _: u8) -> Result<ByteBuffer, HalError> {
        Ok(ByteBuffer::empty())
    }
    fn close_i2c(&mut self, _: u8) -> Result<(), HalError> {
        self.touches.push(Touch::Close);
        if core::mem::take(&mut self.fail_close) {
            return Err(HalError::BoardFault);
        }
        Ok(())
    }
}

/// What the fault-stop hook does on a healthy board: every usable pin, every
/// PWM channel, the bus.
fn everything_released() -> Vec<Touch> {
    let mut expected: Vec<Touch> = ESP32_DEVKIT_V1_DIGITAL_PINS
        .iter()
        .filter(|d| d.has_use())
        .map(|d| Touch::Release(d.gpio))
        .collect();
    expected.extend(
        ESP32_DEVKIT_V1_DIGITAL_PINS
            .iter()
            .filter(|d| d.supports_pwm)
            .map(|d| Touch::ReleasePwm(d.gpio)),
    );
    expected.push(Touch::Close);
    expected
}

#[test]
fn a_failing_i2c_open_closes_the_bus_and_the_next_open_works() {
    let mut board = Esp32Board::devkit_v1(Chip {
        fail_open: true,
        ..Chip::default()
    });
    assert_eq!(board.i2c_open(0), Err(HalError::ResourceBusy));
    assert_eq!(board.backend().touches, [Touch::Open, Touch::Close]);
    assert_eq!(board.i2c_open(0), Ok(0));
}

#[test]
fn a_failing_i2c_open_whose_close_fails_stops_everything() {
    let mut board = Esp32Board::devkit_v1(Chip {
        fail_open: true,
        fail_close: true,
        ..Chip::default()
    });
    assert_eq!(board.i2c_open(0), Err(HalError::BoardFault));
    let mut expected = vec![Touch::Open, Touch::Close];
    expected.extend(everything_released());
    assert_eq!(board.backend().touches, expected);
    assert_eq!(board.i2c_open(0), Ok(0));
}

#[test]
fn a_fault_stop_tries_every_release_and_reports_one_that_failed() {
    for (fail_release_pwm, fail_close) in [(true, false), (false, true)] {
        let mut board = Esp32Board::devkit_v1(Chip {
            fail_release_pwm,
            fail_close,
            ..Chip::default()
        });
        assert!(!board.fault_stop(), "a failed release is reported");
        assert_eq!(board.backend().touches, everything_released());
        assert!(board.fault_stop(), "and the next attempt succeeds");
    }
}

/// One owner per pin: GPIO21 is SDA while bus 0 is open.
#[test]
fn a_bus_line_cannot_be_opened_as_gpio_and_the_run_releases_the_bus() {
    let mut code = Vec::new();
    for op in [
        Op::PushU16(0),
        Op::CallU16(CAP_I2C_OPEN),
        Op::PushU16(21),
        Op::PushU8(1),
        Op::CallU16(CAP_GPIO_OPEN),
        Op::Halt,
    ] {
        let mut buffer = [0u8; 8];
        let len = encode_op(op, &mut buffer).unwrap();
        code.extend_from_slice(&buffer[..len]);
    }
    let mut runtime: Runtime<_, 8, 4> = Runtime::new(Esp32Board::devkit_v1(Chip::default()));
    assert!(runtime.run_code(&code, 100).is_err());
    assert_eq!(
        runtime.hal().backend().touches,
        [Touch::Open, Touch::Close],
        "the pin was never configured, and the bus was closed"
    );
}
