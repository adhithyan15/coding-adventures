//! # The Uno R4 port's release contract (BVM22, "Run-time faults and release")
//!
//! P12 checks each release and close for every argument. This file checks
//! the rest of the contract:
//!
//! | situation                          | what the backend must see                 |
//! |------------------------------------|-------------------------------------------|
//! | an open that fails after attaching | the matching release or close, then the error |
//! | `fault_stop()` on a Minima         | every header pin with a mode, every PWM pin, the DAC and every listed bus released |
//! | `fault_stop()` on a WiFi           | the same (with the WiFi's buses), and the LED matrix released |
//! | `fault_stop()` when every release fails | every release still attempted          |
//! | `fault_stop()` when any one release fails | `false`, and every release still attempted |
//! | `led_matrix_release` on a Minima   | nothing: the board has no matrix          |
//! | a run that drives PWM, DAC, the matrix and every bus, then ends | every one released before the report |
//! | `bus_lines` for every listed bus         | the descriptor's pins; none for an unlisted bus |
//! | a second owner of a pin (GPIO, a bus line, PWM, a chip select) | `ResourceBusy` before the backend is asked, and the first released |

use board_vm_ir::{
    encode_op, Op, CAP_CAN_OPEN, CAP_DAC_WRITE_U12, CAP_I2C_OPEN, CAP_LED_MATRIX_FRAME,
    CAP_PWM_WRITE, CAP_SPI_OPEN, CAP_UART_OPEN,
};
use board_vm_runtime::{
    BoardHal, ByteBuffer, GpioMode, HalError, Level, Runtime, RuntimeErrorKind,
};
use board_vm_uno_r4::{
    Absent, Present, UnoR4AdcBackend, UnoR4Backend, UnoR4Board, UnoR4CanBackend, UnoR4DacBackend,
    UnoR4I2cBackend, UnoR4LedMatrixBackend, UnoR4PwmBackend, UnoR4SpiBackend, UnoR4UartBackend,
    Wifi, UNO_R4_CAN_BUSES, UNO_R4_DIGITAL_PINS, UNO_R4_MINIMA_I2C_BUSES, UNO_R4_MINIMA_UART_BUSES,
    UNO_R4_SPI_BUSES, UNO_R4_WIFI_I2C_BUSES, UNO_R4_WIFI_UART_BUSES,
};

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
    /// An SPI transfer with this chip select.
    Transfer(u8),
    /// An ADC read of this pin.
    Adc(u8),
}

/// A backend that offers everything, records every call, and fails every
/// open (after "attaching") when `fail_opens` is set, or the matrix frame
/// when `fail_matrix` is.
#[derive(Default)]
struct Recorder {
    touches: Vec<Touch>,
    fail_opens: bool,
    fail_matrix: bool,
    /// Every release and close fails (after being recorded).
    fail_releases: bool,
    /// Only this release or close fails (after being recorded).
    fail_only: Option<Touch>,
}

impl Recorder {
    fn open(&mut self, what: &'static str, bus: u8) -> Result<(), HalError> {
        self.touches.push(Touch::Open(what, bus));
        if self.fail_opens {
            // Not BoardFault, which a failed release turns it into.
            Err(HalError::ResourceBusy)
        } else {
            Ok(())
        }
    }
    fn close(&mut self, what: &'static str, bus: u8) -> Result<(), HalError> {
        self.release(Touch::Close(what, bus))
    }
    fn release(&mut self, touch: Touch) -> Result<(), HalError> {
        self.touches.push(touch);
        if self.fail_releases || self.fail_only == Some(touch) {
            Err(HalError::BoardFault)
        } else {
            Ok(())
        }
    }
}

impl UnoR4Backend for Recorder {
    type LedMatrix = Present;
    type Pwm = Present;
    type Adc = Present;
    type Dac = Present;
    type I2c = Present;
    type Spi = Present;
    type Uart = Present;
    type Can = Present;
    type Rtc = Absent;
    type Watchdog = Absent;
    type Storage = Absent;
    type Tcp = Absent;
    type Udp = Absent;
    type Wifi = Absent;
    type Dns = Absent;
    type Bootloader = Absent;

    fn configure_gpio(&mut self, pin: u8, _mode: GpioMode) -> Result<(), HalError> {
        self.touches.push(Touch::Configure(pin));
        if self.fail_opens {
            // Not BoardFault, which a failed release turns it into.
            Err(HalError::ResourceBusy)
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

    fn release_gpio(&mut self, pin: u8) -> Result<(), HalError> {
        self.release(Touch::ReleaseGpio(pin))
    }

    fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
        Ok(())
    }

    fn now_ms(&self) -> u32 {
        0
    }
}

impl UnoR4LedMatrixBackend for Recorder {
    fn led_matrix_frame(&mut self, _frame: [u32; 3]) -> Result<(), HalError> {
        self.touches.push(Touch::Matrix);
        if self.fail_matrix {
            Err(HalError::BoardFault)
        } else {
            Ok(())
        }
    }

    fn release_led_matrix(&mut self) -> Result<(), HalError> {
        self.release(Touch::ReleaseMatrix)
    }
}

impl UnoR4PwmBackend for Recorder {
    fn write_pwm(&mut self, pin: u8, _duty: u16) -> Result<(), HalError> {
        self.touches.push(Touch::Pwm(pin));
        Ok(())
    }

    fn release_pwm(&mut self, pin: u8) -> Result<(), HalError> {
        self.release(Touch::ReleasePwm(pin))
    }
}

impl UnoR4AdcBackend for Recorder {
    fn read_adc(&mut self, pin: u8) -> Result<u16, HalError> {
        self.touches.push(Touch::Adc(pin));
        Ok(0)
    }
}

impl UnoR4DacBackend for Recorder {
    fn write_dac_u12(&mut self, pin: u8, _sample: u16) -> Result<(), HalError> {
        self.touches.push(Touch::Dac(pin));
        Ok(())
    }

    fn release_dac(&mut self, pin: u8) -> Result<(), HalError> {
        self.release(Touch::ReleaseDac(pin))
    }
}

impl UnoR4I2cBackend for Recorder {
    fn open_i2c(&mut self, bus: u8) -> Result<(), HalError> {
        self.open("i2c", bus)
    }

    fn write_i2c_u8(&mut self, _bus: u8, _address: u16, _byte: u8) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn write_i2c(&mut self, _bus: u8, _address: u16, _bytes: &[u8]) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn read_i2c_u8(&mut self, _bus: u8, _address: u16) -> Result<u8, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn read_i2c(&mut self, _bus: u8, _address: u16, _len: u8) -> Result<ByteBuffer, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn transfer_i2c(
        &mut self,
        _bus: u8,
        _address: u16,
        _write_bytes: &[u8],
        _read_len: u8,
    ) -> Result<ByteBuffer, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn close_i2c(&mut self, bus: u8) -> Result<(), HalError> {
        self.close("i2c", bus)
    }
}

impl UnoR4SpiBackend for Recorder {
    fn open_spi(&mut self, bus: u8) -> Result<(), HalError> {
        self.open("spi", bus)
    }

    fn transfer_spi(
        &mut self,
        _bus: u8,
        cs_pin: u8,
        _write_bytes: &[u8],
        _read_len: u8,
    ) -> Result<board_vm_runtime::ByteBuffer, HalError> {
        self.touches.push(Touch::Transfer(cs_pin));
        Ok(board_vm_runtime::ByteBuffer::empty())
    }

    fn close_spi(&mut self, bus: u8) -> Result<(), HalError> {
        self.close("spi", bus)
    }
}

impl UnoR4UartBackend for Recorder {
    fn open_uart(&mut self, bus: u8) -> Result<(), HalError> {
        self.open("uart", bus)
    }

    fn write_uart(&mut self, _bus: u8, _byte: u8) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn read_uart(&mut self, _bus: u8) -> Result<u8, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn close_uart(&mut self, bus: u8) -> Result<(), HalError> {
        self.close("uart", bus)
    }
}

impl UnoR4CanBackend for Recorder {
    fn open_can(&mut self, bus: u8) -> Result<(), HalError> {
        self.open("can", bus)
    }

    fn write_can(&mut self, _bus: u8, _byte: u8) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn read_can(&mut self, _bus: u8) -> Result<u8, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn close_can(&mut self, bus: u8) -> Result<(), HalError> {
        self.close("can", bus)
    }
}

/// Run `$body` with `$board` bound to the board `wifi` selects. The variant
/// is a type, so a test that sweeps both boards has one copy of its body for
/// each.
macro_rules! on_board {
    ($wifi:expr, $recorder:expr, $board:ident => $body:block) => {
        if $wifi {
            #[allow(unused_mut)]
            let mut $board = UnoR4Board::wifi($recorder);
            $body
        } else {
            #[allow(unused_mut)]
            let mut $board = UnoR4Board::minima($recorder);
            $body
        }
    };
}

#[test]
fn an_open_that_fails_releases_what_it_attached() {
    let mut board = UnoR4Board::wifi(Recorder {
        fail_opens: true,
        ..Recorder::default()
    });
    // The release succeeded, so each open returns its own error.
    assert_eq!(
        board.gpio_open(13, GpioMode::Output),
        Err(HalError::ResourceBusy)
    );
    assert_eq!(board.i2c_open(0), Err(HalError::ResourceBusy));
    assert_eq!(board.spi_open(0), Err(HalError::ResourceBusy));
    assert_eq!(board.uart_open(0), Err(HalError::ResourceBusy));
    assert_eq!(board.can_open(0), Err(HalError::ResourceBusy));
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

/// An open that fails and whose own release fails too may leave something
/// driven that no token records: the HAL runs its fault-stop hook (every
/// release it has) and answers `BoardFault`. For the GPIO open and each bus.
#[test]
fn an_open_whose_release_fails_stops_everything() {
    type Open = fn(&mut UnoR4Board<Wifi, Recorder>) -> Result<u32, HalError>;
    let opens: [(Open, Vec<Touch>); 5] = [
        (
            |b| b.gpio_open(13, GpioMode::Output),
            vec![Touch::Configure(13), Touch::ReleaseGpio(13)],
        ),
        (
            |b| b.i2c_open(0),
            vec![Touch::Open("i2c", 0), Touch::Close("i2c", 0)],
        ),
        (
            |b| b.spi_open(0),
            vec![Touch::Open("spi", 0), Touch::Close("spi", 0)],
        ),
        (
            |b| b.uart_open(0),
            vec![Touch::Open("uart", 0), Touch::Close("uart", 0)],
        ),
        (
            |b| b.can_open(0),
            vec![Touch::Open("can", 0), Touch::Close("can", 0)],
        ),
    ];
    for (open, mut expected) in opens {
        let mut board = UnoR4Board::wifi(Recorder {
            fail_opens: true,
            fail_releases: true,
            ..Recorder::default()
        });
        assert_eq!(open(&mut board), Err(HalError::BoardFault));
        expected.extend(fault_stop_expectation(true));
        assert_eq!(board.backend().touches, expected);
    }
}

/// What `fault_stop` must reach, in its order, from this crate's tables:
/// a backend's `release_gpio` undrives only what its `configure_gpio`
/// drove, so a PWM output, the DAC and a bus need their own releases.
fn fault_stop_expectation(wifi: bool) -> Vec<Touch> {
    let gpio = UNO_R4_DIGITAL_PINS
        .iter()
        .filter(|d| d.supports_input || d.supports_output)
        .map(|d| Touch::ReleaseGpio(d.arduino_pin));
    let pwm = UNO_R4_DIGITAL_PINS
        .iter()
        .filter(|d| d.supports_pwm)
        .map(|d| Touch::ReleasePwm(d.arduino_pin));
    let dac = UNO_R4_DIGITAL_PINS
        .iter()
        .filter(|d| d.supports_dac)
        .map(|d| Touch::ReleaseDac(d.arduino_pin));
    let i2c = if wifi {
        &UNO_R4_WIFI_I2C_BUSES[..]
    } else {
        &UNO_R4_MINIMA_I2C_BUSES[..]
    };
    let uart = if wifi {
        &UNO_R4_WIFI_UART_BUSES[..]
    } else {
        &UNO_R4_MINIMA_UART_BUSES[..]
    };
    let mut expected: Vec<Touch> = gpio.chain(pwm).chain(dac).collect();
    expected.extend(i2c.iter().map(|b| Touch::Close("i2c", b.bus)));
    expected.extend(UNO_R4_SPI_BUSES.iter().map(|b| Touch::Close("spi", b.bus)));
    expected.extend(uart.iter().map(|b| Touch::Close("uart", b.bus)));
    expected.extend(UNO_R4_CAN_BUSES.iter().map(|b| Touch::Close("can", b.bus)));
    if wifi {
        expected.push(Touch::ReleaseMatrix);
    }
    expected
}

#[test]
fn fault_stop_undrives_every_pin_output_bus_and_the_wifi_matrix() {
    // The table really has outputs beyond GPIO: six PWM pins and the DAC.
    let minima_expected = fault_stop_expectation(false);
    let count = |want: fn(&Touch) -> bool| minima_expected.iter().filter(|t| want(t)).count();
    assert_eq!(count(|t| matches!(t, Touch::ReleaseGpio(_))), 20);
    assert_eq!(count(|t| matches!(t, Touch::ReleasePwm(_))), 6);
    assert_eq!(count(|t| matches!(t, Touch::ReleaseDac(14))), 1);

    let mut minima = UnoR4Board::minima(Recorder::default());
    assert!(minima.fault_stop(), "every release succeeded");
    assert_eq!(minima.backend().touches, minima_expected);

    let mut wifi = UnoR4Board::wifi(Recorder::default());
    assert!(wifi.fault_stop(), "every release succeeded");
    let wifi_expected = fault_stop_expectation(true);
    assert!(wifi_expected.contains(&Touch::Close("i2c", 1)));
    assert!(wifi_expected.contains(&Touch::Close("uart", 2)));
    assert_eq!(wifi.backend().touches, wifi_expected);

    // A board with no matrix never drove one: nothing to release.
    let before = minima.backend().touches.len();
    assert_eq!(minima.led_matrix_release(), Ok(()));
    assert_eq!(minima.backend().touches.len(), before);
}

/// With no host to retry, one failed release must not stop the others.
#[test]
fn fault_stop_tries_every_release_when_every_release_fails() {
    for wifi in [false, true] {
        let recorder = Recorder {
            fail_releases: true,
            ..Recorder::default()
        };
        on_board!(wifi, recorder, board => {
        assert!(!board.fault_stop(), "a failed release is reported");
        assert_eq!(board.backend().touches, fault_stop_expectation(wifi));
        });
    }
}

/// Each release on its own: `fault_stop` answers `false` when exactly one
/// release or close fails, whichever it is, and still attempts all of them.
/// With every release failing together (above), a `fault_stop` that heeded
/// only some results would still answer `false`; this sweep isolates each
/// result, so one that is ignored (a bus close's, say) answers `true` and
/// fails here.
#[test]
fn fault_stop_reports_each_single_failed_release() {
    for wifi in [false, true] {
        let expected = fault_stop_expectation(wifi);
        for &failing in &expected {
            let recorder = Recorder {
                fail_only: Some(failing),
                ..Recorder::default()
            };
            on_board!(wifi, recorder, board => {
            assert!(
                !board.fault_stop(),
                "wifi {wifi}: {failing:?} failed but fault_stop answered true"
            );
            assert_eq!(
                board.backend().touches,
                expected,
                "wifi {wifi}: {failing:?}"
            );
            });
        }
    }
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

/// Drive PWM on 3, the DAC on A0 (14), the matrix, and open I2C, UART and
/// one of the two buses on D13 (`d13_bus`: SPI's SCK or CAN's RX, which
/// cannot both be open, BVM22 "One owner per pin"), then halt; the matrix
/// frame fails when `fail_matrix` is set.
fn everything(d13_bus: u16) -> Vec<u8> {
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
        Op::CallU16(d13_bus),
        Op::PushU16(0),
        Op::CallU16(CAP_UART_OPEN),
        Op::PushU32(1),
        Op::PushU32(2),
        Op::PushU32(3),
        Op::CallU16(CAP_LED_MATRIX_FRAME),
        Op::Halt,
    ])
}

#[test]
fn a_run_that_ends_releases_every_kind_of_output() {
    for (fail_matrix, d13_bus) in [
        (false, CAP_SPI_OPEN),
        (true, CAP_SPI_OPEN),
        (false, CAP_CAN_OPEN),
        (true, CAP_CAN_OPEN),
    ] {
        let mut runtime: Runtime<_, 16, 8> = Runtime::new(UnoR4Board::wifi(Recorder {
            fail_matrix,
            ..Recorder::default()
        }));
        let result = runtime.run_code(&everything(d13_bus), 100);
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
            Touch::Close(
                if d13_bus == CAP_SPI_OPEN {
                    "spi"
                } else {
                    "can"
                },
                0,
            ),
            Touch::Close("uart", 0),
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

/// A backend shaped like the Uno R4 WiFi's PWM backend: each release undoes
/// only what its own kind drove. `release_gpio` undrives only pins that
/// `configure_gpio` drove, so a PWM output, the DAC or a bus left driven by a
/// program survives every `release_gpio`, and only its own release clears it.
#[derive(Default)]
struct Delegating {
    gpio: Vec<u8>,
    pwm: Vec<u8>,
    dac: Vec<u8>,
    buses: Vec<(&'static str, u8)>,
    matrix: bool,
}

impl Delegating {
    fn driven(&self) -> bool {
        !(self.gpio.is_empty()
            && self.pwm.is_empty()
            && self.dac.is_empty()
            && self.buses.is_empty()
            && !self.matrix)
    }
    fn close(&mut self, kind: &'static str, bus: u8) -> Result<(), HalError> {
        self.buses.retain(|&open| open != (kind, bus));
        Ok(())
    }
}

impl UnoR4Backend for Delegating {
    type LedMatrix = Present;
    type Pwm = Present;
    type Adc = Absent;
    type Dac = Present;
    type I2c = Present;
    type Spi = Present;
    type Uart = Present;
    type Can = Present;
    type Rtc = Absent;
    type Watchdog = Absent;
    type Storage = Absent;
    type Tcp = Absent;
    type Udp = Absent;
    type Wifi = Absent;
    type Dns = Absent;
    type Bootloader = Absent;

    fn configure_gpio(&mut self, pin: u8, _mode: GpioMode) -> Result<(), HalError> {
        self.gpio.push(pin);
        Ok(())
    }

    fn write_gpio(&mut self, _pin: u8, _level: Level) -> Result<(), HalError> {
        Ok(())
    }

    fn read_gpio(&mut self, _pin: u8) -> Result<Level, HalError> {
        Ok(Level::Low)
    }

    fn release_gpio(&mut self, pin: u8) -> Result<(), HalError> {
        self.gpio.retain(|&driven| driven != pin);
        Ok(())
    }

    fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
        Ok(())
    }

    fn now_ms(&self) -> u32 {
        0
    }
}

impl UnoR4LedMatrixBackend for Delegating {
    fn led_matrix_frame(&mut self, _frame: [u32; 3]) -> Result<(), HalError> {
        self.matrix = true;
        Ok(())
    }

    fn release_led_matrix(&mut self) -> Result<(), HalError> {
        self.matrix = false;
        Ok(())
    }
}

impl UnoR4PwmBackend for Delegating {
    fn write_pwm(&mut self, pin: u8, _duty: u16) -> Result<(), HalError> {
        self.pwm.push(pin);
        Ok(())
    }

    fn release_pwm(&mut self, pin: u8) -> Result<(), HalError> {
        self.pwm.retain(|&driven| driven != pin);
        Ok(())
    }
}

impl UnoR4DacBackend for Delegating {
    fn write_dac_u12(&mut self, pin: u8, _sample: u16) -> Result<(), HalError> {
        self.dac.push(pin);
        Ok(())
    }

    fn release_dac(&mut self, pin: u8) -> Result<(), HalError> {
        self.dac.retain(|&driven| driven != pin);
        Ok(())
    }
}

impl UnoR4I2cBackend for Delegating {
    fn open_i2c(&mut self, bus: u8) -> Result<(), HalError> {
        self.buses.push(("i2c", bus));
        Ok(())
    }

    fn write_i2c_u8(&mut self, _bus: u8, _address: u16, _byte: u8) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn write_i2c(&mut self, _bus: u8, _address: u16, _bytes: &[u8]) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn read_i2c_u8(&mut self, _bus: u8, _address: u16) -> Result<u8, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn read_i2c(&mut self, _bus: u8, _address: u16, _len: u8) -> Result<ByteBuffer, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn transfer_i2c(
        &mut self,
        _bus: u8,
        _address: u16,
        _write_bytes: &[u8],
        _read_len: u8,
    ) -> Result<ByteBuffer, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn close_i2c(&mut self, bus: u8) -> Result<(), HalError> {
        self.close("i2c", bus)
    }
}

impl UnoR4SpiBackend for Delegating {
    fn open_spi(&mut self, bus: u8) -> Result<(), HalError> {
        self.buses.push(("spi", bus));
        Ok(())
    }

    fn transfer_spi(
        &mut self,
        _bus: u8,
        _cs_pin: u8,
        _write_bytes: &[u8],
        _read_len: u8,
    ) -> Result<ByteBuffer, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn close_spi(&mut self, bus: u8) -> Result<(), HalError> {
        self.close("spi", bus)
    }
}

impl UnoR4UartBackend for Delegating {
    fn open_uart(&mut self, bus: u8) -> Result<(), HalError> {
        self.buses.push(("uart", bus));
        Ok(())
    }

    fn write_uart(&mut self, _bus: u8, _byte: u8) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn read_uart(&mut self, _bus: u8) -> Result<u8, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn close_uart(&mut self, bus: u8) -> Result<(), HalError> {
        self.close("uart", bus)
    }
}

impl UnoR4CanBackend for Delegating {
    fn open_can(&mut self, bus: u8) -> Result<(), HalError> {
        self.buses.push(("can", bus));
        Ok(())
    }

    fn write_can(&mut self, _bus: u8, _byte: u8) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn read_can(&mut self, _bus: u8) -> Result<u8, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn close_can(&mut self, bus: u8) -> Result<(), HalError> {
        self.close("can", bus)
    }
}

/// Drive every PWM pin, the DAC, the matrix and every bus the WiFi lists
/// (with no handle bookkeeping: a board with no host has only `fault_stop`),
/// then check that `fault_stop` leaves nothing driven.
#[test]
fn fault_stop_leaves_nothing_driven_when_each_release_undoes_only_its_own_kind() {
    let mut board = UnoR4Board::wifi(Delegating::default());
    board.gpio_open(2, GpioMode::Output).unwrap();
    for descriptor in UNO_R4_DIGITAL_PINS.iter() {
        if descriptor.supports_pwm {
            board
                .pwm_write(u16::from(descriptor.arduino_pin), 1000)
                .unwrap();
        }
        if descriptor.supports_dac {
            board
                .dac_write_u12(u16::from(descriptor.arduino_pin), 0x123)
                .unwrap();
        }
    }
    board.led_matrix_frame([1, 2, 3]).unwrap();
    for bus in UNO_R4_WIFI_I2C_BUSES.iter() {
        board.i2c_open(u16::from(bus.bus)).unwrap();
    }
    for bus in UNO_R4_SPI_BUSES.iter() {
        board.spi_open(u16::from(bus.bus)).unwrap();
    }
    for bus in UNO_R4_WIFI_UART_BUSES.iter() {
        board.uart_open(u16::from(bus.bus)).unwrap();
    }
    for bus in UNO_R4_CAN_BUSES.iter() {
        board.can_open(u16::from(bus.bus)).unwrap();
    }
    assert_eq!(board.backend().pwm.len(), 6);
    assert_eq!(board.backend().buses.len(), 7);

    board.fault_stop();
    let left = board.backend();
    assert!(
        !left.driven(),
        "gpio {:?} pwm {:?} dac {:?} buses {:?} matrix {}",
        left.gpio,
        left.pwm,
        left.dac,
        left.buses,
        left.matrix
    );
}

/// The lines each bus reports to the runtime are its descriptor's pins, on
/// both variants; a bus a variant does not list has none.
#[test]
fn bus_lines_come_from_the_descriptor_tables() {
    use board_vm_runtime::{BusKind, BusLines};
    for wifi in [false, true] {
        on_board!(wifi, Recorder::default(), board => {
        let i2c: &[_] = if wifi {
            &UNO_R4_WIFI_I2C_BUSES
        } else {
            &UNO_R4_MINIMA_I2C_BUSES
        };
        for bus in i2c {
            let want = [u16::from(bus.sda_pin), u16::from(bus.scl_pin)];
            assert_eq!(board.bus_lines(BusKind::I2c, bus.bus.into()).pins(), want);
        }
        for bus in UNO_R4_SPI_BUSES.iter() {
            let want = [bus.copi_pin, bus.cipo_pin, bus.sck_pin].map(u16::from);
            assert_eq!(board.bus_lines(BusKind::Spi, bus.bus.into()).pins(), want);
        }
        let uart: &[_] = if wifi {
            &UNO_R4_WIFI_UART_BUSES
        } else {
            &UNO_R4_MINIMA_UART_BUSES
        };
        for bus in uart {
            let want = [bus.tx_pin, bus.rx_pin].map(u16::from);
            assert_eq!(board.bus_lines(BusKind::Uart, bus.bus.into()).pins(), want);
        }
        for bus in UNO_R4_CAN_BUSES.iter() {
            let want = [bus.tx_pin, bus.rx_pin].map(u16::from);
            assert_eq!(board.bus_lines(BusKind::Can, bus.bus.into()).pins(), want);
        }
        for kind in [BusKind::I2c, BusKind::Spi, BusKind::Uart, BusKind::Can] {
            assert_eq!(board.bus_lines(kind, 9), BusLines::NONE);
            assert_eq!(board.bus_lines(kind, 0x100), BusLines::NONE);
        }
        });
    }
}

/// Security round 2, item 3, and the cross-owner follow-up (BVM22, "One
/// owner per pin"), on the real descriptors: D11 to D13 against the header
/// SPI bus, A4/A5 (D18/D19) against the header I2C bus, D0/D1 against the
/// header UART, D10/D13 against CAN, a chip select against CAN's TX, and
/// PWM against GPIO, each in both orders. The second owner is refused with
/// `ResourceBusy` before the backend opens it, and the fault releases the
/// first.
#[test]
fn a_pin_has_one_owner_across_gpio_buses_and_outputs() {
    use board_vm_ir::{CAP_GPIO_OPEN, CAP_SPI_TRANSFER};
    let gpio = |pin: u16| {
        vec![
            Op::PushU16(pin),
            Op::PushU8(1),
            Op::CallU16(CAP_GPIO_OPEN),
            Op::Drop,
        ]
    };
    let open =
        |capability: u16, bus: u16| vec![Op::PushU16(bus), Op::CallU16(capability), Op::Drop];
    let pwm = |pin: u16| vec![Op::PushU16(pin), Op::PushU16(9), Op::CallU16(CAP_PWM_WRITE)];
    let dac = |pin: u16| {
        vec![
            Op::PushU16(pin),
            Op::PushU16(9),
            Op::CallU16(CAP_DAC_WRITE_U12),
        ]
    };
    let adc = |pin: u16| {
        vec![
            Op::PushU16(pin),
            Op::CallU16(board_vm_ir::CAP_ADC_READ),
            Op::Drop,
        ]
    };
    let chip_select = |pin: u16| {
        vec![
            Op::PushU16(0),
            Op::CallU16(CAP_SPI_OPEN),
            Op::PushU16(pin),
            Op::PushBytes { offset: 0, len: 0 },
            Op::PushU8(0),
            Op::CallU16(CAP_SPI_TRANSFER),
            Op::Drop,
        ]
    };
    // (name, first, second, the backend's name for the refused open)
    let header_uart = |wifi: bool| if wifi { 1 } else { 0 };
    for wifi in [false, true] {
        let cases: Vec<(&str, Vec<Op>, Vec<Op>)> = vec![
            ("gpio 11, spi", gpio(11), open(CAP_SPI_OPEN, 0)),
            ("spi, gpio 12", open(CAP_SPI_OPEN, 0), gpio(12)),
            ("spi, gpio 13", open(CAP_SPI_OPEN, 0), gpio(13)),
            ("gpio 18, i2c", gpio(18), open(CAP_I2C_OPEN, 0)),
            ("i2c, gpio 19", open(CAP_I2C_OPEN, 0), gpio(19)),
            (
                "gpio 0, uart",
                gpio(0),
                open(CAP_UART_OPEN, header_uart(wifi)),
            ),
            (
                "uart, gpio 1",
                open(CAP_UART_OPEN, header_uart(wifi)),
                gpio(1),
            ),
            ("spi, can", open(CAP_SPI_OPEN, 0), open(CAP_CAN_OPEN, 0)),
            ("can, spi", open(CAP_CAN_OPEN, 0), open(CAP_SPI_OPEN, 0)),
            ("chip select 10, gpio 10", chip_select(10), gpio(10)),
            ("gpio 10, chip select 10", gpio(10), chip_select(10)),
            ("pwm 10, chip select 10", pwm(10), chip_select(10)),
            ("gpio 3, pwm 3", gpio(3), pwm(3)),
            ("pwm 3, gpio 3", pwm(3), gpio(3)),
            ("dac a0, adc a0", dac(14), adc(14)),
            ("i2c, adc a4", open(CAP_I2C_OPEN, 0), adc(18)),
            ("gpio a1, adc a1", gpio(15), adc(15)),
        ];
        for (name, first, second) in cases {
            // A chip select's own (free) SPI bus is opened before the
            // transfer is refused.
            let own_bus = usize::from(second.contains(&Op::CallU16(CAP_SPI_TRANSFER)));
            let mut ops = first;
            ops.extend(second);
            ops.push(Op::Halt);
            let recorder = Recorder::default();
            on_board!(wifi, recorder, board => {
            let mut runtime: Runtime<_, 16, 8> = Runtime::new(board);
            let code = assemble(&ops);
            let module = board_vm_ir::Module {
                flags: 0,
                max_stack: 16,
                code: &code,
                const_pool: &[],
            };
            let error = runtime.run_module(&module, 100).unwrap_err();
            assert_eq!(
                error.kind,
                RuntimeErrorKind::ResourceBusy,
                "wifi {wifi}: {name}"
            );
            // Only the first owner's open (and a chip select's bus) reached
            // the backend; no transfer did.
            let touches = &runtime.hal().backend().touches;
            let opens = touches
                .iter()
                .filter(|t| {
                    matches!(
                        t,
                        Touch::Open(..)
                            | Touch::Configure(_)
                            | Touch::Pwm(_)
                            | Touch::Dac(_)
                            | Touch::Adc(_)
                    )
                })
                .count();
            assert_eq!(opens, 1 + own_bus, "wifi {wifi}: {name}: {touches:?}");
            let transfers = touches
                .iter()
                .filter(|t| matches!(t, Touch::Transfer(_)))
                .count();
            let first_transfers = usize::from(name.starts_with("chip select"));
            assert_eq!(transfers, first_transfers, "wifi {wifi}: {name}");
            assert!(!runtime.holds_resources(), "wifi {wifi}: {name}");
            });
        }
    }
}

/// `storage_size` is answered from the table, so it has no backend call for
/// the slot to refuse: the board checks the slot itself. `Recorder` has no
/// storage.
#[test]
fn a_board_without_storage_reports_no_storage_size() {
    let mut board = UnoR4Board::wifi(Recorder::default());
    assert_eq!(board.storage_size(0), Err(HalError::UnsupportedMode));
    assert!(board.backend().touches.is_empty());
}
