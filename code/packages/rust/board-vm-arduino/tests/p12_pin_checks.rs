//! # P12: the Arduino HAL checks every pin before touching hardware
//!
//! BVM22's property P12: for every call that takes a pin, and every pin or
//! mode the board's pin table forbids, the HAL returns `InvalidPin` or
//! `UnsupportedMode` and touches no hardware.
//!
//! Exhaustive over every `u16` pin number in every GPIO mode, and over every
//! `u16` token plus tokens above `u16::MAX` whose low bits name a real pin,
//! on every one of the 26 Arduino targets. The backend records every call;
//! the oracle reads only the target's public pin table.
//!
//! The board also refuses to be built from a descriptor that is not one of
//! the crate's constants: a copy of a constant with its pin list changed
//! builds nothing.

use board_vm_arduino::{
    ArduinoBackend, ArduinoBoard, ArduinoTargetDescriptor, DigitalPinDescriptor, ARDUINO_PIN_COUNT,
    ARDUINO_TARGETS, ARDUINO_UNO_R3,
};
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Touch {
    Open(u8, GpioMode),
    Write(u32),
    Read(u32),
    Close(u32),
}

#[derive(Default)]
struct Recorder {
    touches: Vec<Touch>,
}

impl ArduinoBackend for Recorder {
    fn gpio_open(&mut self, pin: u8, mode: GpioMode) -> Result<u32, HalError> {
        self.touches.push(Touch::Open(pin, mode));
        Ok(u32::from(pin))
    }
    fn gpio_write(&mut self, token: u32, _level: Level) -> Result<(), HalError> {
        self.touches.push(Touch::Write(token));
        Ok(())
    }
    fn gpio_read(&mut self, token: u32) -> Result<Level, HalError> {
        self.touches.push(Touch::Read(token));
        Ok(Level::Low)
    }
    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        self.touches.push(Touch::Close(token));
        Ok(())
    }

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        Ok(self.now_ms())
    }
}

const MODES: [GpioMode; 4] = [
    GpioMode::Input,
    GpioMode::Output,
    GpioMode::InputPullup,
    GpioMode::InputPulldown,
];

fn pin_answer(
    target: &ArduinoTargetDescriptor,
    pin: u32,
    offered: impl Fn(DigitalPinDescriptor) -> bool,
) -> Result<u8, HalError> {
    match target
        .digital_pins
        .iter()
        .copied()
        .find(|d| u32::from(d.pin) == pin)
    {
        None => Err(HalError::InvalidPin),
        Some(d) if offered(d) => Ok(d.pin),
        Some(_) => Err(HalError::UnsupportedMode),
    }
}

fn offers(d: DigitalPinDescriptor, mode: GpioMode) -> bool {
    match mode {
        GpioMode::Input => d.supports_input,
        GpioMode::Output => d.supports_output,
        GpioMode::InputPullup => d.supports_input && d.supports_pullup,
        GpioMode::InputPulldown => d.supports_input && d.supports_pulldown,
    }
}

fn tokens() -> impl Iterator<Item = u32> {
    (0..=u32::from(u16::MAX)).chain(
        [0x1_0000u32, 0x0100_0000, 0x8000_0000]
            .into_iter()
            .flat_map(|high| (0..96u32).map(move |low| high | low))
            .chain([u32::MAX]),
    )
}

/// Run `call` on an empty record and check it against `expected`: on a
/// refusal the error and no touch; otherwise success and exactly `touch`.
fn check(
    board: &mut ArduinoBoard<Recorder>,
    what: &str,
    value: u32,
    expected: Result<Touch, HalError>,
    call: impl FnOnce(&mut ArduinoBoard<Recorder>) -> Result<(), HalError>,
) {
    board.backend_mut().touches.clear();
    let answer = call(board);
    let touched = core::mem::take(&mut board.backend_mut().touches);
    match expected {
        Ok(touch) => {
            assert_eq!(answer, Ok(()), "{what}({value:#x})");
            assert_eq!(touched, vec![touch], "{what}({value:#x})");
        }
        Err(error) => {
            assert_eq!(answer, Err(error), "{what}({value:#x})");
            assert!(touched.is_empty(), "{what}({value:#x}) touched {touched:?}");
        }
    }
}

#[test]
fn pin_count_covers_every_target() {
    let highest = ARDUINO_TARGETS
        .iter()
        .flat_map(|t| t.digital_pins.iter().map(|d| u16::from(d.pin)))
        .max()
        .unwrap();
    assert_eq!(ARDUINO_PIN_COUNT, highest + 1);
}

#[test]
fn p12_every_gpio_call_answers_from_the_target_pin_table() {
    for target in ARDUINO_TARGETS.iter() {
        let mut board = ArduinoBoard::new(target, Recorder::default()).unwrap();
        let id = target.board_id;
        for value in tokens() {
            if let Ok(pin) = u16::try_from(value) {
                for mode in MODES {
                    let expected = pin_answer(target, value, |d| offers(d, mode))
                        .map(|p| Touch::Open(p, mode));
                    check(&mut board, id, value, expected, |b| {
                        b.gpio_open(pin, mode).map(|_| ())
                    });
                }
            }
            let write =
                pin_answer(target, value, |d| d.supports_output).map(|_| Touch::Write(value));
            check(&mut board, id, value, write, |b| {
                b.gpio_write(value, Level::High)
            });
            let read = pin_answer(target, value, |d| d.supports_input).map(|_| Touch::Read(value));
            check(&mut board, id, value, read, |b| {
                b.gpio_read(value).map(|_| ())
            });
            // A pin with no mode (a serial link's D0/D1) was never opened:
            // closing it is Ok and touches nothing.
            let modeless = pin_answer(target, value, |_| true).is_ok()
                && pin_answer(target, value, |d| d.supports_input || d.supports_output).is_err();
            if modeless {
                board.backend_mut().touches.clear();
                assert_eq!(board.gpio_close(value), Ok(()), "{id} close {value}");
                assert!(board.backend().touches.is_empty(), "{id} close {value}");
            } else {
                let close = pin_answer(target, value, |_| true).map(|_| Touch::Close(value));
                check(&mut board, id, value, close, |b| b.gpio_close(value));
            }
        }
    }
}

#[test]
fn a_descriptor_that_is_not_a_crate_constant_builds_no_board() {
    static WIDER: [DigitalPinDescriptor; 1] = [DigitalPinDescriptor {
        pin: 200,
        label: "forged",
        supports_input: true,
        supports_output: true,
        supports_pullup: true,
        supports_pulldown: true,
        supports_adc: false,
        supports_pwm: false,
        notes: "",
    }];
    let mut forged = ARDUINO_UNO_R3;
    forged.digital_pins = &WIDER;
    assert!(ArduinoBoard::new(&forged, Recorder::default()).is_none());
    // Every constant builds, and the board reports the constant back.
    for target in ARDUINO_TARGETS.iter() {
        let board = ArduinoBoard::new(target, Recorder::default()).unwrap();
        assert_eq!(board.target(), target);
    }
}
