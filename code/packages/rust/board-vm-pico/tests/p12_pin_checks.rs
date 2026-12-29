//! # P12: the board-vm-pico HAL checks every pin before touching hardware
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
//! The Pico and Pico W tables both span GP0 to GP28; on the Pico W the lines
//! to the wireless chip (GP23 to GP25) have no mode. Both boards are
//! checked, each against its own table. Closing a pin with no mode is `Ok`
//! and touches nothing (it was never opened).
//! The calls this port does not implement (PWM, ADC, DAC, every bus) are
//! refused for every pin and bus without a backend call.

use board_vm_pico::{
    DigitalPinDescriptor, PicoBackend, PicoBoard, PICO_DIGITAL_PINS, PICO_PIN_COUNT,
    PICO_W_DIGITAL_PINS, PICO_W_WIRELESS_PINS,
};
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Touch {
    Configure(u8, GpioMode),
    Write(u32),
    Read(u32),
    Release(u8),
}

#[derive(Default)]
struct Recorder {
    touches: Vec<Touch>,
}

impl PicoBackend for Recorder {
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

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        Ok(self.now_ms())
    }
    fn release_gpio(&mut self, pin: u8) -> Result<(), HalError> {
        self.touches.push(Touch::Release(pin));
        Ok(())
    }
}

const MODES: [GpioMode; 4] = [
    GpioMode::Input,
    GpioMode::Output,
    GpioMode::InputPullup,
    GpioMode::InputPulldown,
];

fn table_pin(table: &[DigitalPinDescriptor], pin: u32) -> Option<DigitalPinDescriptor> {
    table
        .iter()
        .copied()
        .find(|descriptor| u32::from(descriptor.gpio) == pin)
}

fn pin_answer(
    table: &[DigitalPinDescriptor],
    pin: u32,
    offered: impl Fn(DigitalPinDescriptor) -> bool,
) -> Result<u8, HalError> {
    match table_pin(table, pin) {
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
    let highest = PICO_DIGITAL_PINS
        .iter()
        .map(|d| u16::from(d.gpio))
        .max()
        .unwrap();
    assert_eq!(PICO_PIN_COUNT, highest + 1);
    assert_eq!(PICO_PIN_COUNT, 29);
}

#[test]
fn p12_every_gpio_call_answers_from_the_pin_table() {
    for (mut board, table) in [
        (PicoBoard::pico(Recorder::default()), &PICO_DIGITAL_PINS),
        (PicoBoard::pico_w(Recorder::default()), &PICO_W_DIGITAL_PINS),
    ] {
        let mut allowed = 0usize;
        let mut refused = 0usize;
        for value in tokens() {
            if let Ok(pin) = u16::try_from(value) {
                for mode in MODES {
                    let expected = pin_answer(table, value, |d| offers(d, mode));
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
                let expected = pin_answer(table, value, |d| {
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
            // no mode was never opened: Ok, nothing touched.
            let expected = pin_answer(table, value, |_| true);
            let modeless =
                table_pin(table, value).is_some_and(|d| !d.supports_input && !d.supports_output);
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
                // Not implemented on this port: refused, nothing touched.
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
        assert!(allowed > 40, "only {allowed} allowed opens");
        assert!(refused > 200_000, "only {refused} refused opens");
    }
}

/// BVM22, "Transport pins have no mode": on a Pico W the wireless chip's
/// lines have none (the Pico's GP25, its LED, keeps every mode).
#[test]
fn the_pico_w_wireless_lines_have_no_mode() {
    for gpio in PICO_W_WIRELESS_PINS {
        let w = table_pin(&PICO_W_DIGITAL_PINS, u32::from(gpio)).unwrap();
        assert!(!w.supports_input && !w.supports_output, "GP{gpio}");
        assert!(!w.supports_pwm && !w.supports_adc, "GP{gpio}");
        let pico = table_pin(&PICO_DIGITAL_PINS, u32::from(gpio)).unwrap();
        assert!(pico.supports_input && pico.supports_output, "GP{gpio}");
    }
    // Every other pin is the same in both tables.
    for (pico, w) in PICO_DIGITAL_PINS.iter().zip(PICO_W_DIGITAL_PINS.iter()) {
        if !PICO_W_WIRELESS_PINS.contains(&pico.gpio) {
            assert_eq!(pico, w);
        }
    }
}
