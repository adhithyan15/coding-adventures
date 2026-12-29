//! # The Uno R4 port's release contract (BVM22, "Run-time faults and release")
//!
//! P12 checks each release and close for every argument. This file checks
//! the rest of the contract:
//!
//! | situation                          | what the backend must see                 |
//! |------------------------------------|-------------------------------------------|
//! | an open that fails after attaching | the matching release or close, then the error |
//! | `fault_stop()` on a Minima         | every header pin with a mode released     |
//! | `fault_stop()` on a WiFi           | the same, and the LED matrix released     |
//! | `led_matrix_release` on a Minima   | nothing: the board has no matrix          |
//! | a run that drives PWM, DAC, the matrix and every bus, then ends | every one released before the report |

use board_vm_ir::{
    encode_op, Op, CAP_CAN_OPEN, CAP_DAC_WRITE_U12, CAP_I2C_OPEN, CAP_LED_MATRIX_FRAME,
    CAP_PWM_WRITE, CAP_SPI_OPEN, CAP_UART_OPEN,
};
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level, Runtime, RuntimeErrorKind};
use board_vm_uno_r4::{UnoR4Backend, UnoR4Board, UNO_R4_DIGITAL_PINS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Touch {
    Configure(u8),
    Pwm(u8),
    Dac(u8),
    Matrix,
    Open(&'static str, u8),
    ReleaseGpio(u8),
    ReleasePwm(u8),
    ReleaseDac(u8),
    ReleaseMatrix,
    Close(&'static str, u8),
}

/// A backend that offers everything, records every call, and fails every
/// open (after "attaching") when `fail_opens` is set, or the matrix frame
/// when `fail_matrix` is.
#[derive(Default)]
struct Recorder {
    touches: Vec<Touch>,
    fail_opens: bool,
    fail_matrix: bool,
}

impl Recorder {
    fn open(&mut self, what: &'static str, bus: u8) -> Result<(), HalError> {
        self.touches.push(Touch::Open(what, bus));
        if self.fail_opens {
            Err(HalError::BoardFault)
        } else {
            Ok(())
        }
    }
    fn close(&mut self, what: &'static str, bus: u8) -> Result<(), HalError> {
        self.touches.push(Touch::Close(what, bus));
        Ok(())
    }
}

impl UnoR4Backend for Recorder {
    fn configure_gpio(&mut self, pin: u8, _mode: GpioMode) -> Result<(), HalError> {
        self.touches.push(Touch::Configure(pin));
        if self.fail_opens {
            Err(HalError::BoardFault)
        } else {
            Ok(())
        }
    }
    fn write_gpio(&mut self, _pin: u8, _level: Level) -> Result<(), HalError> {
        Ok(())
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
        self.touches.push(Touch::ReleaseGpio(pin));
        Ok(())
    }
    fn release_pwm(&mut self, pin: u8) -> Result<(), HalError> {
        self.touches.push(Touch::ReleasePwm(pin));
        Ok(())
    }
    fn release_dac(&mut self, pin: u8) -> Result<(), HalError> {
        self.touches.push(Touch::ReleaseDac(pin));
        Ok(())
    }
    fn release_led_matrix(&mut self) -> Result<(), HalError> {
        self.touches.push(Touch::ReleaseMatrix);
        Ok(())
    }
    fn close_i2c(&mut self, bus: u8) -> Result<(), HalError> {
        self.close("i2c", bus)
    }
    fn close_spi(&mut self, bus: u8) -> Result<(), HalError> {
        self.close("spi", bus)
    }
    fn close_uart(&mut self, bus: u8) -> Result<(), HalError> {
        self.close("uart", bus)
    }
    fn close_can(&mut self, bus: u8) -> Result<(), HalError> {
        self.close("can", bus)
    }
    fn supports_pwm(&self) -> bool {
        true
    }
    fn supports_dac(&self) -> bool {
        true
    }
    fn supports_i2c(&self) -> bool {
        true
    }
    fn supports_spi(&self) -> bool {
        true
    }
    fn supports_uart(&self) -> bool {
        true
    }
    fn supports_can(&self) -> bool {
        true
    }
    fn write_pwm(&mut self, pin: u8, _duty: u16) -> Result<(), HalError> {
        self.touches.push(Touch::Pwm(pin));
        Ok(())
    }
    fn write_dac_u12(&mut self, pin: u8, _sample: u16) -> Result<(), HalError> {
        self.touches.push(Touch::Dac(pin));
        Ok(())
    }
    fn led_matrix_frame(&mut self, _frame: [u32; 3]) -> Result<(), HalError> {
        self.touches.push(Touch::Matrix);
        if self.fail_matrix {
            Err(HalError::BoardFault)
        } else {
            Ok(())
        }
    }
    fn open_i2c(&mut self, bus: u8) -> Result<(), HalError> {
        self.open("i2c", bus)
    }
    fn open_spi(&mut self, bus: u8) -> Result<(), HalError> {
        self.open("spi", bus)
    }
    fn open_uart(&mut self, bus: u8) -> Result<(), HalError> {
        self.open("uart", bus)
    }
    fn open_can(&mut self, bus: u8) -> Result<(), HalError> {
        self.open("can", bus)
    }
}

#[test]
fn an_open_that_fails_releases_what_it_attached() {
    let mut board = UnoR4Board::wifi(Recorder {
        fail_opens: true,
        ..Recorder::default()
    });
    assert_eq!(
        board.gpio_open(13, GpioMode::Output),
        Err(HalError::BoardFault)
    );
    assert_eq!(board.i2c_open(0), Err(HalError::BoardFault));
    assert_eq!(board.spi_open(0), Err(HalError::BoardFault));
    assert_eq!(board.uart_open(0), Err(HalError::BoardFault));
    assert_eq!(board.can_open(0), Err(HalError::BoardFault));
    assert_eq!(
        board.backend().touches,
        [
            Touch::Configure(13),
            Touch::ReleaseGpio(13),
            Touch::Open("i2c", 0),
            Touch::Close("i2c", 0),
            Touch::Open("spi", 0),
            Touch::Close("spi", 0),
            Touch::Open("uart", 0),
            Touch::Close("uart", 0),
            Touch::Open("can", 0),
            Touch::Close("can", 0),
        ]
    );
}

#[test]
fn fault_stop_undrives_every_header_pin_and_the_wifi_matrix() {
    let pins: Vec<Touch> = UNO_R4_DIGITAL_PINS
        .iter()
        .filter(|d| d.supports_input || d.supports_output)
        .map(|d| Touch::ReleaseGpio(d.arduino_pin))
        .collect();
    assert_eq!(pins.len(), 20);

    let mut minima = UnoR4Board::minima(Recorder::default());
    minima.fault_stop();
    assert_eq!(minima.backend().touches, pins);

    let mut wifi = UnoR4Board::wifi(Recorder::default());
    wifi.fault_stop();
    let mut expected = pins.clone();
    expected.push(Touch::ReleaseMatrix);
    assert_eq!(wifi.backend().touches, expected);

    // A board with no matrix never drove one: nothing to release.
    assert_eq!(minima.led_matrix_release(), Ok(()));
    assert_eq!(minima.backend().touches, pins);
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

/// Drive PWM on 3, the DAC on A0 (14), the matrix, and open one of every
/// bus, then halt; the matrix frame fails when `fail_matrix` is set.
fn everything() -> Vec<u8> {
    assemble(&[
        Op::PushU16(3),
        Op::PushU16(1000),
        Op::CallU16(CAP_PWM_WRITE),
        Op::PushU16(14),
        Op::PushU16(0x123),
        Op::CallU16(CAP_DAC_WRITE_U12),
        Op::PushU16(0),
        Op::CallU16(CAP_I2C_OPEN),
        Op::PushU16(0),
        Op::CallU16(CAP_SPI_OPEN),
        Op::PushU16(0),
        Op::CallU16(CAP_UART_OPEN),
        Op::PushU16(0),
        Op::CallU16(CAP_CAN_OPEN),
        Op::PushU32(1),
        Op::PushU32(2),
        Op::PushU32(3),
        Op::CallU16(CAP_LED_MATRIX_FRAME),
        Op::Halt,
    ])
}

#[test]
fn a_run_that_ends_releases_every_kind_of_output() {
    for fail_matrix in [false, true] {
        let mut runtime: Runtime<_, 16, 8> = Runtime::new(UnoR4Board::wifi(Recorder {
            fail_matrix,
            ..Recorder::default()
        }));
        let result = runtime.run_code(&everything(), 100);
        if fail_matrix {
            assert_eq!(result.unwrap_err().kind, RuntimeErrorKind::BoardFault);
        } else {
            let report = result.unwrap();
            assert_eq!((report.open_handles, report.stack_depth), (0, 0));
        }
        let touches = &runtime.hal().backend().touches;
        for released in [
            Touch::ReleasePwm(3),
            Touch::ReleaseDac(14),
            Touch::ReleaseMatrix,
            Touch::Close("i2c", 0),
            Touch::Close("spi", 0),
            Touch::Close("uart", 0),
            Touch::Close("can", 0),
        ] {
            assert_eq!(
                touches.iter().filter(|&&t| t == released).count(),
                1,
                "fail_matrix {fail_matrix}: {released:?} in {touches:?}"
            );
        }
        assert!(!runtime.holds_resources());
    }
}
