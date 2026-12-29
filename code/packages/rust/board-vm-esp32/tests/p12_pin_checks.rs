//! # P12: the board-vm-esp32 HAL checks every pin before touching hardware
//!
//! BVM22's property P12: for every call that takes a pin, and every pin or
//! mode the board's pin table forbids (reserved pins included), the HAL
//! returns `InvalidPin` or `UnsupportedMode` and touches no hardware.
//!
//! Exhaustive over every `u16` pin number in every GPIO mode, and over every
//! `u16` token plus tokens above `u16::MAX` whose low bits name a real pin
//! (what a truncating check would wrongly accept). The backend records every
//! call; the oracle reads only the public pin table.
//!
//! ```text
//!   allowed by the table  ->  Ok, and exactly one backend call naming it
//!   anything else         ->  the expected error, and no backend call
//! ```
//!
//! Which pins have which use is BVM28's pin table: the strapping pins, the
//! host link's and the flash pins have no mode; 34 and 35 are inputs only,
//! 36 and 39 ADC only; ADC is on ADC1 pins only.
//!
//! The same oracle runs twice: over a board whose backend has I2C, ADC and
//! PWM, and over one whose backend has none of them, where every such call is
//! refused and the backend hears nothing.

use board_vm_esp32::{
    Absent, DigitalPinDescriptor, Esp32AdcBackend, Esp32Backend, Esp32Board, Esp32I2cBackend,
    Esp32PwmBackend, Present, ESP32_DEVKIT_V1_DIGITAL_PINS, ESP32_DEVKIT_V1_I2C_BUSES,
    ESP32_DEVKIT_V1_PIN_COUNT, ESP32_I2C_MAX_TRANSFER_BYTES,
};
use board_vm_runtime::{BoardHal, BusKind, ByteBuffer, GpioMode, HalError, Level};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Touch {
    Configure(u8, GpioMode),
    Write(u32),
    Read(u32),
    Release(u8),
    Pwm(u8, u16),
    ReleasePwm(u8),
    Adc(u8),
    I2cOpen(u8),
    I2c(&'static str, u8, u16),
    I2cClose(u8),
}

/// A backend with no optional feature.
#[derive(Default)]
struct Recorder {
    touches: Vec<Touch>,
}

/// A backend with every optional feature. It never fails, so any error a call
/// returns came from the board's own checks.
#[derive(Default)]
struct Full {
    touches: Vec<Touch>,
}

macro_rules! recording_gpio {
    ($type:ty, $slot:ident) => {
        impl Esp32Backend for $type {
            type I2c = $slot;
            type Adc = $slot;
            type Pwm = $slot;
            fn configure_gpio(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError> {
                self.touches.push(Touch::Configure(pin, mode));
                Ok(())
            }
            fn write_gpio(&mut self, pin: u8, _level: Level) -> Result<(), HalError> {
                self.touches.push(Touch::Write(u32::from(pin)));
                Ok(())
            }
            fn read_gpio(&mut self, pin: u8) -> Result<Level, HalError> {
                self.touches.push(Touch::Read(u32::from(pin)));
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
                Ok(())
            }
        }
    };
}
recording_gpio!(Recorder, Absent);
recording_gpio!(Full, Present);

impl Esp32PwmBackend for Full {
    fn write_pwm(&mut self, pin: u8, duty: u16) -> Result<(), HalError> {
        self.touches.push(Touch::Pwm(pin, duty));
        Ok(())
    }
    fn release_pwm(&mut self, pin: u8) -> Result<(), HalError> {
        self.touches.push(Touch::ReleasePwm(pin));
        Ok(())
    }
}

impl Esp32AdcBackend for Full {
    fn read_adc(&mut self, pin: u8) -> Result<u16, HalError> {
        self.touches.push(Touch::Adc(pin));
        Ok(0)
    }
}

impl Full {
    fn i2c(&mut self, what: &'static str, bus: u8, address: u16) -> Result<(), HalError> {
        self.touches.push(Touch::I2c(what, bus, address));
        Ok(())
    }
}

impl Esp32I2cBackend for Full {
    fn open_i2c(&mut self, bus: u8) -> Result<(), HalError> {
        self.touches.push(Touch::I2cOpen(bus));
        Ok(())
    }
    fn write_i2c_u8(&mut self, bus: u8, address: u16, _: u8) -> Result<(), HalError> {
        self.i2c("write_u8", bus, address)
    }
    fn write_i2c(&mut self, bus: u8, address: u16, _: &[u8]) -> Result<(), HalError> {
        self.i2c("write", bus, address)
    }
    fn read_i2c_u8(&mut self, bus: u8, address: u16) -> Result<u8, HalError> {
        self.i2c("read_u8", bus, address).map(|()| 0)
    }
    fn read_i2c(&mut self, bus: u8, address: u16, _: u8) -> Result<ByteBuffer, HalError> {
        self.i2c("read", bus, address)?;
        ByteBuffer::from_slice(&[0]).map_err(|_| HalError::BoardFault)
    }
    fn transfer_i2c(
        &mut self,
        bus: u8,
        address: u16,
        _: &[u8],
        _: u8,
    ) -> Result<ByteBuffer, HalError> {
        self.i2c("transfer", bus, address)?;
        ByteBuffer::from_slice(&[0]).map_err(|_| HalError::BoardFault)
    }
    fn close_i2c(&mut self, bus: u8) -> Result<(), HalError> {
        self.touches.push(Touch::I2cClose(bus));
        Ok(())
    }
}

const MODES: [GpioMode; 4] = [
    GpioMode::Input,
    GpioMode::Output,
    GpioMode::InputPullup,
    GpioMode::InputPulldown,
];

fn table_pin(pin: u32) -> Option<DigitalPinDescriptor> {
    ESP32_DEVKIT_V1_DIGITAL_PINS
        .iter()
        .copied()
        .find(|descriptor| u32::from(descriptor.gpio) == pin)
}

fn pin_answer(pin: u32, offered: impl Fn(DigitalPinDescriptor) -> bool) -> Result<u8, HalError> {
    match table_pin(pin) {
        None => Err(HalError::InvalidPin),
        Some(descriptor) if offered(descriptor) => Ok(descriptor.gpio),
        Some(_) => Err(HalError::UnsupportedMode),
    }
}

fn offers(descriptor: DigitalPinDescriptor, mode: GpioMode) -> bool {
    match mode {
        GpioMode::Input => descriptor.supports_input,
        GpioMode::Output => descriptor.supports_output,
        GpioMode::InputPullup => descriptor.supports_input && descriptor.supports_pullup,
        GpioMode::InputPulldown => descriptor.supports_input && descriptor.supports_pulldown,
    }
}

fn tokens() -> impl Iterator<Item = u32> {
    let wide = [0x1_0000u32, 0x10_0000, 0x0100_0000, 0x8000_0000];
    (0..=u32::from(u16::MAX)).chain(
        wide.into_iter()
            .flat_map(|high| (0..64u32).map(move |low| high | low))
            .chain([u32::MAX]),
    )
}

#[test]
fn pin_count_is_the_highest_pin_plus_one() {
    let highest = ESP32_DEVKIT_V1_DIGITAL_PINS
        .iter()
        .map(|d| u16::from(d.gpio))
        .max()
        .unwrap();
    assert_eq!(ESP32_DEVKIT_V1_PIN_COUNT, highest + 1);
    assert_eq!(ESP32_DEVKIT_V1_PIN_COUNT, 40);
}

#[test]
fn p12_every_gpio_call_answers_from_the_pin_table() {
    for mut board in [Esp32Board::devkit_v1(Recorder::default())] {
        let mut allowed = 0usize;
        let mut refused = 0usize;
        for value in tokens() {
            if let Ok(pin) = u16::try_from(value) {
                for mode in MODES {
                    let expected = pin_answer(value, |d| offers(d, mode));
                    board.backend_mut().touches.clear();
                    let answer = board.gpio_open(pin, mode);
                    let touched = core::mem::take(&mut board.backend_mut().touches);
                    match expected {
                        Ok(p) => {
                            allowed += 1;
                            assert!(answer.is_ok(), "gpio_open({value}, {mode:?}) = {answer:?}");
                            assert_eq!(
                                touched,
                                vec![Touch::Configure(p, mode)],
                                "gpio_open({value})"
                            );
                        }
                        Err(error) => {
                            refused += 1;
                            assert_eq!(answer, Err(error), "gpio_open({value}, {mode:?})");
                            assert!(
                                touched.is_empty(),
                                "gpio_open({value}, {mode:?}) touched {touched:?}"
                            );
                        }
                    }
                }
            }
            for (what, offered) in [("gpio_write", true), ("gpio_read", false)] {
                let expected = pin_answer(value, |d| {
                    if offered {
                        d.supports_output
                    } else {
                        d.supports_input
                    }
                });
                board.backend_mut().touches.clear();
                let answer = if offered {
                    board.gpio_write(value, Level::High).map(|_| ())
                } else {
                    board.gpio_read(value).map(|_| ())
                };
                let touched = core::mem::take(&mut board.backend_mut().touches);
                match expected {
                    Ok(p) => {
                        assert_eq!(answer, Ok(()), "{what}({value:#x})");
                        let p = u32::from(p);
                        let touch = if offered {
                            Touch::Write(p)
                        } else {
                            Touch::Read(p)
                        };
                        assert_eq!(touched, vec![touch], "{what}({value:#x})");
                    }
                    Err(error) => {
                        assert_eq!(answer, Err(error), "{what}({value:#x})");
                        assert!(touched.is_empty(), "{what}({value:#x}) touched {touched:?}");
                    }
                }
            }
            // gpio_close undrives the pin the token names, and refuses a
            // token that names no pin without touching anything. A pin with
            // no mode (flash, transport) was never opened: Ok, untouched.
            let expected = pin_answer(value, |_| true);
            let modeless = table_pin(value)
                .is_some_and(|d| !d.supports_input && !d.supports_output && !d.supports_adc);
            board.backend_mut().touches.clear();
            let answer = board.gpio_close(value);
            let touched = core::mem::take(&mut board.backend_mut().touches);
            match expected {
                Ok(_) if modeless => {
                    assert_eq!(answer, Ok(()), "gpio_close({value:#x})");
                    assert!(
                        touched.is_empty(),
                        "gpio_close({value:#x}) touched {touched:?}"
                    );
                }
                Ok(p) => {
                    assert_eq!(answer, Ok(()), "gpio_close({value:#x})");
                    assert_eq!(touched, vec![Touch::Release(p)], "gpio_close({value:#x})");
                }
                Err(error) => {
                    assert_eq!(answer, Err(error), "gpio_close({value:#x})");
                    assert!(
                        touched.is_empty(),
                        "gpio_close({value:#x}) touched {touched:?}"
                    );
                }
            }
            if let Ok(pin) = u16::try_from(value) {
                // Refused by an image without the feature, and by every
                // image for DAC, SPI, UART and CAN: nothing touched.
                board.backend_mut().touches.clear();
                assert!(board.pwm_write(pin, 1).is_err());
                assert!(board.adc_read(pin).is_err());
                assert!(board.dac_write_u12(pin, 1).is_err());
                assert!(board.i2c_open(pin).is_err());
                assert!(board.spi_open(pin).is_err());
                assert!(board.uart_open(pin).is_err());
                assert!(board.can_open(pin).is_err());
                assert!(board.backend().touches.is_empty());
            }
        }
        assert!(allowed > 50, "only {allowed} allowed opens");
        assert!(refused > 200_000, "only {refused} refused opens");
    }
}

/// Run `call` from an empty record and require exactly what the table says.
fn expect<T: core::fmt::Debug>(
    board: &mut Esp32Board<Full>,
    what: &str,
    expected: Result<Touch, HalError>,
    call: impl FnOnce(&mut Esp32Board<Full>) -> Result<T, HalError>,
) {
    board.backend_mut().touches.clear();
    let answer = call(board);
    let touched = core::mem::take(&mut board.backend_mut().touches);
    match expected {
        Ok(touch) => {
            assert!(answer.is_ok(), "{what} = {answer:?}");
            assert_eq!(touched, vec![touch], "{what}");
        }
        Err(error) => {
            assert_eq!(answer.err(), Some(error), "{what}");
            assert!(touched.is_empty(), "{what} touched {touched:?}");
        }
    }
}

#[test]
fn p12_pwm_and_adc_answer_from_the_pin_table() {
    let mut board = Esp32Board::devkit_v1(Full::default());
    for pin in 0..=u16::MAX {
        let value = u32::from(pin);
        let pwm = pin_answer(value, |d| d.supports_pwm);
        expect(
            &mut board,
            "pwm_write",
            pwm.map(|p| Touch::Pwm(p, 7)),
            |b| b.pwm_write(pin, 7),
        );
        let adc = pin_answer(value, |d| d.supports_adc);
        expect(&mut board, "adc_read", adc.map(Touch::Adc), |b| {
            b.adc_read(pin)
        });

        // Releasing a pin that cannot carry PWM is Ok and touches nothing.
        board.backend_mut().touches.clear();
        assert_eq!(board.pwm_release(pin), Ok(()), "pwm_release({pin})");
        let expected: Vec<Touch> = pwm.ok().map(Touch::ReleasePwm).into_iter().collect();
        assert_eq!(board.backend().touches, expected, "pwm_release({pin})");

        for other in ["dac", "spi", "uart", "can"] {
            board.backend_mut().touches.clear();
            let refused = match other {
                "dac" => board.dac_write_u12(pin, 1).is_err(),
                "spi" => board.spi_open(pin).is_err(),
                "uart" => board.uart_open(pin).is_err(),
                _ => board.can_open(pin).is_err(),
            };
            assert!(
                refused && board.backend().touches.is_empty(),
                "{other} {pin}"
            );
        }
    }
}

fn listed_bus(value: u32) -> Result<u8, HalError> {
    ESP32_DEVKIT_V1_I2C_BUSES
        .iter()
        .find(|bus| u32::from(bus.bus) == value)
        .map(|bus| bus.bus)
        .ok_or(HalError::InvalidPin)
}

#[test]
fn p12_i2c_answers_from_the_bus_list() {
    let mut board = Esp32Board::devkit_v1(Full::default());
    for value in tokens() {
        let bus = listed_bus(value);
        if let Ok(number) = u16::try_from(value) {
            expect(&mut board, "i2c_open", bus.map(Touch::I2cOpen), |b| {
                b.i2c_open(number)
            });
            let lines = board.bus_lines(BusKind::I2c, number);
            match bus {
                Ok(_) => assert_eq!(lines.pins(), [21, 22]),
                Err(_) => assert!(lines.pins().is_empty(), "bus {number}"),
            }
        }
        let t = value;
        let touch = |what| bus.map(|bus| Touch::I2c(what, bus, 0x76));
        expect(&mut board, "write_u8", touch("write_u8"), |b| {
            b.i2c_write_u8(t, 0x76, 1)
        });
        expect(&mut board, "write", touch("write"), |b| {
            b.i2c_write(t, 0x76, &[1])
        });
        expect(&mut board, "read_u8", touch("read_u8"), |b| {
            b.i2c_read_u8(t, 0x76)
        });
        expect(&mut board, "read", touch("read"), |b| {
            b.i2c_read(t, 0x76, 1)
        });
        expect(&mut board, "transfer", touch("transfer"), |b| {
            b.i2c_transfer(t, 0x76, &[1], 1)
        });
        expect(&mut board, "close", bus.map(Touch::I2cClose), |b| {
            b.i2c_close(t)
        });
    }
    // Addresses are seven bits: anything above is refused untouched.
    for address in 0..=u16::MAX {
        let expected = if address <= 0x7f {
            Ok(Touch::I2c("write", 0, address))
        } else {
            Err(HalError::InvalidPin)
        };
        expect(&mut board, "address", expected, |b| {
            b.i2c_write(0, address, &[1])
        });
    }
    // At most 32 bytes each way: longer is refused untouched.
    for len in 0..=u8::MAX {
        let fits = usize::from(len) <= ESP32_I2C_MAX_TRANSFER_BYTES;
        let answer = |what| {
            if fits {
                Ok(Touch::I2c(what, 0, 0x76))
            } else {
                Err(HalError::UnsupportedMode)
            }
        };
        let bytes = vec![0; usize::from(len)];
        expect(&mut board, "write length", answer("write"), |b| {
            b.i2c_write(0, 0x76, &bytes)
        });
        expect(&mut board, "read length", answer("read"), |b| {
            b.i2c_read(0, 0x76, len)
        });
        expect(&mut board, "transfer write", answer("transfer"), |b| {
            b.i2c_transfer(0, 0x76, &bytes, 1)
        });
        expect(&mut board, "transfer read", answer("transfer"), |b| {
            b.i2c_transfer(0, 0x76, &[0], len)
        });
    }
    for kind in [BusKind::Spi, BusKind::Uart, BusKind::Can] {
        assert!(board.bus_lines(kind, 0).pins().is_empty());
    }
}

/// The two images differ in exactly the three bits their slots say.
#[test]
fn the_feature_set_follows_the_slots() {
    use board_vm_ir::{Feature, FeatureSet};
    assert_eq!(
        <Esp32Board<Recorder> as BoardHal>::FEATURES,
        FeatureSet::blink_mvp()
    );
    assert_eq!(
        <Esp32Board<Full> as BoardHal>::FEATURES,
        FeatureSet::blink_mvp()
            .with(Feature::I2c)
            .with(Feature::Adc)
            .with(Feature::Pwm)
    );
}
