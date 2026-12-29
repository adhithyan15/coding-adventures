//! # P12: the Uno R4 HAL checks every pin and bus before touching hardware
//!
//! BVM22's property P12: for every call that takes a pin or a bus, and every
//! pin, mode or bus the board's pin table forbids, the HAL returns
//! `InvalidPin` or `UnsupportedMode` and touches no hardware.
//!
//! The test is exhaustive over every `u16` pin and bus number, and over
//! every `u16` token plus tokens above `u16::MAX` that share their low bits
//! with a real pin or bus (the values a masking or truncating check would
//! wrongly accept). It runs on both variants.
//!
//! The backend records every call it receives. Each HAL call starts from an
//! empty record, and the expected answer and record come from an oracle that
//! reads only this crate's public tables:
//!
//! ```text
//!   allowed by the table  ->  Ok, and exactly one backend call naming it
//!   anything else         ->  the expected error, and no backend call
//! ```
//!
//! "Allowed" for a pin means: in `UNO_R4_DIGITAL_PINS`, and offering the
//! use (the GPIO mode; output to write; input to read; `supports_pwm`,
//! `supports_adc`, `supports_dac`). For a bus: in the variant's bus list. A
//! pin that exists but is not offered for the use is `UnsupportedMode`; no
//! such pin or bus is `InvalidPin`.

use board_vm_runtime::{BoardHal, ByteBuffer, GpioMode, HalError, Level};
use board_vm_uno_r4::{
    DigitalPinDescriptor, UnoR4Backend, UnoR4Board, UnoR4Variant, UNO_R4_CAN_BUSES,
    UNO_R4_DIGITAL_PINS, UNO_R4_MINIMA_I2C_BUSES, UNO_R4_MINIMA_UART_BUSES, UNO_R4_PIN_COUNT,
    UNO_R4_SPI_BUSES, UNO_R4_WIFI_I2C_BUSES, UNO_R4_WIFI_UART_BUSES,
};

/// One call the backend received, with the pin or bus it named.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Touch {
    Configure(u8, GpioMode),
    Write(u8),
    Read(u8),
    Pwm(u8),
    Adc(u8),
    Dac(u8),
    I2cOpen(u8),
    I2c(u8),
    SpiOpen(u8),
    Spi(u8, u8),
    UartOpen(u8),
    Uart(u8),
    CanOpen(u8),
    Can(u8),
    GpioRelease(u8),
    PwmRelease(u8),
    DacRelease(u8),
    MatrixRelease,
    I2cClose(u8),
    SpiClose(u8),
    UartClose(u8),
    CanClose(u8),
}

/// A backend that offers everything and records every call. It never
/// fails, so any error a call returns came from the board's own checks.
#[derive(Default)]
struct Recorder {
    touches: Vec<Touch>,
}

impl Recorder {
    fn ok_buffer() -> Result<ByteBuffer, HalError> {
        Ok(ByteBuffer::empty())
    }
}

impl UnoR4Backend for Recorder {
    fn configure_gpio(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError> {
        self.touches.push(Touch::Configure(pin, mode));
        Ok(())
    }
    fn write_gpio(&mut self, pin: u8, _level: Level) -> Result<(), HalError> {
        self.touches.push(Touch::Write(pin));
        Ok(())
    }
    fn read_gpio(&mut self, pin: u8) -> Result<Level, HalError> {
        self.touches.push(Touch::Read(pin));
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
        self.touches.push(Touch::GpioRelease(pin));
        Ok(())
    }
    fn release_pwm(&mut self, pin: u8) -> Result<(), HalError> {
        self.touches.push(Touch::PwmRelease(pin));
        Ok(())
    }
    fn release_dac(&mut self, pin: u8) -> Result<(), HalError> {
        self.touches.push(Touch::DacRelease(pin));
        Ok(())
    }
    fn release_led_matrix(&mut self) -> Result<(), HalError> {
        self.touches.push(Touch::MatrixRelease);
        Ok(())
    }
    fn close_i2c(&mut self, bus: u8) -> Result<(), HalError> {
        self.touches.push(Touch::I2cClose(bus));
        Ok(())
    }
    fn close_spi(&mut self, bus: u8) -> Result<(), HalError> {
        self.touches.push(Touch::SpiClose(bus));
        Ok(())
    }
    fn close_uart(&mut self, bus: u8) -> Result<(), HalError> {
        self.touches.push(Touch::UartClose(bus));
        Ok(())
    }
    fn close_can(&mut self, bus: u8) -> Result<(), HalError> {
        self.touches.push(Touch::CanClose(bus));
        Ok(())
    }
    fn supports_pwm(&self) -> bool {
        true
    }
    fn supports_adc(&self) -> bool {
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
    fn read_adc(&mut self, pin: u8) -> Result<u16, HalError> {
        self.touches.push(Touch::Adc(pin));
        Ok(0)
    }
    fn write_dac_u12(&mut self, pin: u8, _sample: u16) -> Result<(), HalError> {
        self.touches.push(Touch::Dac(pin));
        Ok(())
    }
    fn open_i2c(&mut self, bus: u8) -> Result<(), HalError> {
        self.touches.push(Touch::I2cOpen(bus));
        Ok(())
    }
    fn open_spi(&mut self, bus: u8) -> Result<(), HalError> {
        self.touches.push(Touch::SpiOpen(bus));
        Ok(())
    }
    fn open_uart(&mut self, bus: u8) -> Result<(), HalError> {
        self.touches.push(Touch::UartOpen(bus));
        Ok(())
    }
    fn open_can(&mut self, bus: u8) -> Result<(), HalError> {
        self.touches.push(Touch::CanOpen(bus));
        Ok(())
    }
    fn write_uart(&mut self, bus: u8, _byte: u8) -> Result<(), HalError> {
        self.touches.push(Touch::Uart(bus));
        Ok(())
    }
    fn read_uart(&mut self, bus: u8) -> Result<u8, HalError> {
        self.touches.push(Touch::Uart(bus));
        Ok(0)
    }
    fn write_can(&mut self, bus: u8, _byte: u8) -> Result<(), HalError> {
        self.touches.push(Touch::Can(bus));
        Ok(())
    }
    fn read_can(&mut self, bus: u8) -> Result<u8, HalError> {
        self.touches.push(Touch::Can(bus));
        Ok(0)
    }
    fn transfer_spi(
        &mut self,
        bus: u8,
        cs_pin: u8,
        _write_bytes: &[u8],
        _read_len: u8,
    ) -> Result<ByteBuffer, HalError> {
        self.touches.push(Touch::Spi(bus, cs_pin));
        Self::ok_buffer()
    }
    fn write_i2c_u8(&mut self, bus: u8, _address: u16, _byte: u8) -> Result<(), HalError> {
        self.touches.push(Touch::I2c(bus));
        Ok(())
    }
    fn write_i2c(&mut self, bus: u8, _address: u16, _bytes: &[u8]) -> Result<(), HalError> {
        self.touches.push(Touch::I2c(bus));
        Ok(())
    }
    fn read_i2c_u8(&mut self, bus: u8, _address: u16) -> Result<u8, HalError> {
        self.touches.push(Touch::I2c(bus));
        Ok(0)
    }
    fn read_i2c(&mut self, bus: u8, _address: u16, _len: u8) -> Result<ByteBuffer, HalError> {
        self.touches.push(Touch::I2c(bus));
        Self::ok_buffer()
    }
    fn transfer_i2c(
        &mut self,
        bus: u8,
        _address: u16,
        _write_bytes: &[u8],
        _read_len: u8,
    ) -> Result<ByteBuffer, HalError> {
        self.touches.push(Touch::I2c(bus));
        Self::ok_buffer()
    }
}

const MODES: [GpioMode; 4] = [
    GpioMode::Input,
    GpioMode::Output,
    GpioMode::InputPullup,
    GpioMode::InputPulldown,
];

// ---------------------------------------------------------------------------
// The oracle: only the public tables.
// ---------------------------------------------------------------------------

fn table_pin(pin: u32) -> Option<DigitalPinDescriptor> {
    UNO_R4_DIGITAL_PINS
        .iter()
        .copied()
        .find(|descriptor| u32::from(descriptor.arduino_pin) == pin)
}

/// The answer for using `pin` where `offered` says whether the pin offers
/// that use: `Ok(pin)` if it does, `UnsupportedMode` if the pin exists but
/// does not, `InvalidPin` if there is no such pin.
fn pin_answer(pin: u32, offered: impl Fn(DigitalPinDescriptor) -> bool) -> Result<u8, HalError> {
    match table_pin(pin) {
        None => Err(HalError::InvalidPin),
        Some(descriptor) if offered(descriptor) => Ok(descriptor.arduino_pin),
        Some(_) => Err(HalError::UnsupportedMode),
    }
}

fn mode_offered(mode: GpioMode) -> impl Fn(DigitalPinDescriptor) -> bool {
    move |d| match mode {
        GpioMode::Input => d.supports_input,
        GpioMode::Output => d.supports_output,
        GpioMode::InputPullup => d.supports_input && d.supports_pullup,
        GpioMode::InputPulldown => d.supports_input && d.supports_pulldown,
    }
}

struct Buses {
    i2c: Vec<u8>,
    spi: Vec<u8>,
    uart: Vec<u8>,
    can: Vec<u8>,
}

fn buses(variant: UnoR4Variant) -> Buses {
    let (i2c, uart): (Vec<u8>, Vec<u8>) = match variant {
        UnoR4Variant::Minima => (
            UNO_R4_MINIMA_I2C_BUSES.iter().map(|b| b.bus).collect(),
            UNO_R4_MINIMA_UART_BUSES.iter().map(|b| b.bus).collect(),
        ),
        UnoR4Variant::Wifi => (
            UNO_R4_WIFI_I2C_BUSES.iter().map(|b| b.bus).collect(),
            UNO_R4_WIFI_UART_BUSES.iter().map(|b| b.bus).collect(),
        ),
    };
    Buses {
        i2c,
        spi: UNO_R4_SPI_BUSES.iter().map(|b| b.bus).collect(),
        uart,
        can: UNO_R4_CAN_BUSES.iter().map(|b| b.bus).collect(),
    }
}

fn bus_answer(listed: &[u8], bus: u32) -> Result<u8, HalError> {
    listed
        .iter()
        .copied()
        .find(|candidate| u32::from(*candidate) == bus)
        .ok_or(HalError::InvalidPin)
}

fn board(variant: UnoR4Variant) -> UnoR4Board<Recorder> {
    match variant {
        UnoR4Variant::Minima => UnoR4Board::minima(Recorder::default()),
        UnoR4Variant::Wifi => UnoR4Board::wifi(Recorder::default()),
    }
}

/// Every value a pin, bus or token check sees: all of `u16`, plus values
/// above it whose low 8 or 16 bits name a real pin or bus.
fn tokens() -> impl Iterator<Item = u32> {
    let wide = [0x1_0000u32, 0x10_0000, 0x12_0000, 0x0100_0000, 0x8000_0000];
    (0..=u32::from(u16::MAX)).chain(
        wide.into_iter()
            .flat_map(|high| (0..32u32).map(move |low| high | low))
            .chain([u32::MAX, u32::MAX - 0xff]),
    )
}

/// Check one call: run it on a fresh record, compare the answer, and
/// require exactly `touch` (or nothing, on a refusal).
fn check<T: PartialEq + core::fmt::Debug>(
    board: &mut UnoR4Board<Recorder>,
    what: &str,
    value: u32,
    expected: Result<T, HalError>,
    touch: impl Fn() -> Touch,
    call: impl FnOnce(&mut UnoR4Board<Recorder>) -> Result<T, HalError>,
) {
    board.backend_mut().touches.clear();
    let answer = call(board);
    let touched = core::mem::take(&mut board.backend_mut().touches);
    let refused = expected.is_err();
    assert_eq!(answer, expected, "{what}({value:#x})");
    if refused {
        assert!(
            touched.is_empty(),
            "{what}({value:#x}) was refused but touched {touched:?}"
        );
    } else {
        assert_eq!(touched, vec![touch()], "{what}({value:#x})");
    }
}

#[test]
fn pin_count_is_the_highest_pin_plus_one() {
    let highest = UNO_R4_DIGITAL_PINS
        .iter()
        .map(|d| u16::from(d.arduino_pin))
        .max()
        .unwrap();
    assert_eq!(UNO_R4_PIN_COUNT, highest + 1);
    assert_eq!(UNO_R4_PIN_COUNT, 20);
    // The RA4M1 has no pull-downs; the table must say so.
    assert!(UNO_R4_DIGITAL_PINS.iter().all(|d| !d.supports_pulldown));
}

#[test]
fn p12_every_pin_taking_call_answers_from_the_table() {
    for variant in [UnoR4Variant::Minima, UnoR4Variant::Wifi] {
        let mut board = board(variant);
        let mut allowed = 0usize;
        for value in tokens() {
            let as_u16 = u16::try_from(value);
            if let Ok(pin) = as_u16 {
                for mode in MODES {
                    let expected = pin_answer(value, mode_offered(mode)).map(u32::from);
                    allowed += usize::from(expected.is_ok());
                    let p = expected.unwrap_or(0) as u8;
                    check(
                        &mut board,
                        "gpio_open",
                        value,
                        expected,
                        || Touch::Configure(p, mode),
                        |b| b.gpio_open(pin, mode),
                    );
                }
                let expected = pin_answer(value, |d| d.supports_pwm).map(|_| ());
                check(
                    &mut board,
                    "pwm_write",
                    value,
                    expected,
                    || Touch::Pwm(pin as u8),
                    |b| b.pwm_write(pin, 1),
                );
                let expected = pin_answer(value, |d| d.supports_adc).map(|_| 0u16);
                check(
                    &mut board,
                    "adc_read",
                    value,
                    expected,
                    || Touch::Adc(pin as u8),
                    |b| b.adc_read(pin),
                );
                let expected = pin_answer(value, |d| d.supports_dac).map(|_| ());
                check(
                    &mut board,
                    "dac_write_u12",
                    value,
                    expected,
                    || Touch::Dac(pin as u8),
                    |b| b.dac_write_u12(pin, 0x123),
                );
                // A PWM or DAC release reaches the backend only for a pin
                // the write could have driven; for any other it is `Ok`
                // with nothing touched (the write refused it first).
                for (what, offered, touch) in [
                    (
                        "pwm_release",
                        pin_answer(value, |d| d.supports_pwm).is_ok(),
                        Touch::PwmRelease(pin as u8),
                    ),
                    (
                        "dac_release",
                        pin_answer(value, |d| d.supports_dac).is_ok(),
                        Touch::DacRelease(pin as u8),
                    ),
                ] {
                    board.backend_mut().touches.clear();
                    let answer = if what == "pwm_release" {
                        board.pwm_release(pin)
                    } else {
                        board.dac_release(pin)
                    };
                    let touched = core::mem::take(&mut board.backend_mut().touches);
                    assert_eq!(answer, Ok(()), "{what}({value:#x})");
                    let expected = if offered { vec![touch] } else { vec![] };
                    assert_eq!(touched, expected, "{what}({value:#x})");
                }
                // A chip-select pin must be able to drive, and must not be
                // one of the bus's own lines (BVM22, "The SPI chip select").
                let bus_line = UNO_R4_SPI_BUSES
                    .iter()
                    .filter(|d| d.bus == 0)
                    .any(|d| [d.copi_pin, d.cipo_pin, d.sck_pin].contains(&(pin as u8)));
                let busy = if bus_line {
                    Err(HalError::ResourceBusy)
                } else {
                    Ok(())
                };
                let expected = pin_answer(value, |d| d.supports_output).and(busy);
                check(
                    &mut board,
                    "spi_transfer(cs)",
                    value,
                    expected,
                    || Touch::Spi(0, pin as u8),
                    |b| b.spi_transfer(0, pin, &[0x9f], 0).map(|_| ()),
                );
            }
            // Tokens: every value, including those above u16::MAX.
            let expected = pin_answer(value, |d| d.supports_output).map(|_| ());
            let p = value as u8;
            check(
                &mut board,
                "gpio_write",
                value,
                expected,
                || Touch::Write(p),
                |b| b.gpio_write(value, Level::High),
            );
            let expected = pin_answer(value, |d| d.supports_input).map(|_| Level::Low);
            check(
                &mut board,
                "gpio_read",
                value,
                expected,
                || Touch::Read(p),
                |b| b.gpio_read(value),
            );
            // Closing undrives the pin the token names, in whatever mode.
            let expected = pin_answer(value, |_| true).map(|_| ());
            check(
                &mut board,
                "gpio_close",
                value,
                expected,
                || Touch::GpioRelease(p),
                |b| b.gpio_close(value),
            );
        }
        assert!(allowed > 50, "{variant:?}: only {allowed} allowed opens");
    }
}

#[test]
fn p12_every_bus_taking_call_answers_from_the_variant_bus_list() {
    for variant in [UnoR4Variant::Minima, UnoR4Variant::Wifi] {
        let listed = buses(variant);
        let mut board = board(variant);
        for value in tokens() {
            let b8 = value as u8;
            if let Ok(bus) = u16::try_from(value) {
                let opens: [(&str, &[u8], Touch); 4] = [
                    ("i2c_open", &listed.i2c, Touch::I2cOpen(b8)),
                    ("spi_open", &listed.spi, Touch::SpiOpen(b8)),
                    ("uart_open", &listed.uart, Touch::UartOpen(b8)),
                    ("can_open", &listed.can, Touch::CanOpen(b8)),
                ];
                for (what, list, touch) in opens {
                    let expected = bus_answer(list, value).map(u32::from);
                    check(
                        &mut board,
                        what,
                        value,
                        expected,
                        || touch.clone(),
                        |b| match what {
                            "i2c_open" => b.i2c_open(bus),
                            "spi_open" => b.spi_open(bus),
                            "uart_open" => b.uart_open(bus),
                            _ => b.can_open(bus),
                        },
                    );
                }
            }
            // Calls on a token: the token must be exactly a listed bus.
            let i2c = bus_answer(&listed.i2c, value).map(|_| ());
            check(
                &mut board,
                "i2c_write_u8",
                value,
                i2c,
                || Touch::I2c(b8),
                |b| b.i2c_write_u8(value, 0x3c, 1),
            );
            check(
                &mut board,
                "i2c_write",
                value,
                i2c,
                || Touch::I2c(b8),
                |b| b.i2c_write(value, 0x3c, &[1]),
            );
            check(
                &mut board,
                "i2c_read_u8",
                value,
                i2c,
                || Touch::I2c(b8),
                |b| b.i2c_read_u8(value, 0x3c).map(|_| ()),
            );
            check(
                &mut board,
                "i2c_read",
                value,
                i2c,
                || Touch::I2c(b8),
                |b| b.i2c_read(value, 0x3c, 1).map(|_| ()),
            );
            check(
                &mut board,
                "i2c_transfer",
                value,
                i2c,
                || Touch::I2c(b8),
                |b| b.i2c_transfer(value, 0x3c, &[1], 1).map(|_| ()),
            );
            let spi = bus_answer(&listed.spi, value).map(|_| ());
            check(
                &mut board,
                "spi_transfer",
                value,
                spi,
                || Touch::Spi(b8, 10),
                |b| b.spi_transfer(value, 10, &[1], 1).map(|_| ()),
            );
            let uart = bus_answer(&listed.uart, value).map(|_| ());
            check(
                &mut board,
                "uart_write",
                value,
                uart,
                || Touch::Uart(b8),
                |b| b.uart_write(value, 1),
            );
            check(
                &mut board,
                "uart_read",
                value,
                uart,
                || Touch::Uart(b8),
                |b| b.uart_read(value).map(|_| ()),
            );
            // Each close takes the token exactly as the bus calls do.
            let closes: [(&str, &[u8], Touch); 4] = [
                ("i2c_close", &listed.i2c, Touch::I2cClose(b8)),
                ("spi_close", &listed.spi, Touch::SpiClose(b8)),
                ("uart_close", &listed.uart, Touch::UartClose(b8)),
                ("can_close", &listed.can, Touch::CanClose(b8)),
            ];
            for (what, list, touch) in closes {
                check(
                    &mut board,
                    what,
                    value,
                    bus_answer(list, value).map(|_| ()),
                    || touch.clone(),
                    |b| match what {
                        "i2c_close" => b.i2c_close(value),
                        "spi_close" => b.spi_close(value),
                        "uart_close" => b.uart_close(value),
                        _ => b.can_close(value),
                    },
                );
            }
            let can = bus_answer(&listed.can, value).map(|_| ());
            check(
                &mut board,
                "can_write",
                value,
                can,
                || Touch::Can(b8),
                |b| b.can_write(value, 1),
            );
            check(
                &mut board,
                "can_read",
                value,
                can,
                || Touch::Can(b8),
                |b| b.can_read(value).map(|_| ()),
            );
        }
    }
}

#[test]
fn the_wifi_and_minima_bus_lists_differ_where_the_boards_do() {
    // A bus that exists only on the WiFi (Qwiic I2C bus 1, the module UART
    // bus 2) is refused on the Minima, before the backend hears of it.
    let mut minima = UnoR4Board::minima(Recorder::default());
    assert_eq!(minima.i2c_open(1), Err(HalError::InvalidPin));
    assert_eq!(minima.uart_open(2), Err(HalError::InvalidPin));
    assert!(minima.backend().touches.is_empty());
    let mut wifi = UnoR4Board::wifi(Recorder::default());
    assert_eq!(wifi.i2c_open(1), Ok(1));
    assert_eq!(wifi.uart_open(2), Ok(2));
}
