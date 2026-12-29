//! # The Arduino port's release contract (BVM22, "Run-time faults and release")
//!
//! | situation                    | what the backend must see                       |
//! |------------------------------|-------------------------------------------------|
//! | `gpio_open` that fails       | the pin closed (undriven), then the error       |
//! | `fault_stop()`               | every pin with a mode closed, except D0 and D1 on a board whose host link is the serial bridge there |

use board_vm_arduino::{serial_transport_on_d0_d1, ArduinoBackend, ArduinoBoard, ARDUINO_TARGETS};
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level};

#[derive(Default)]
struct Recorder {
    opened: Vec<u8>,
    closed: Vec<u32>,
    fail_open: bool,
}

impl ArduinoBackend for Recorder {
    fn gpio_open(&mut self, pin: u8, _mode: GpioMode) -> Result<u32, HalError> {
        self.opened.push(pin);
        if self.fail_open {
            Err(HalError::BoardFault)
        } else {
            Ok(u32::from(pin))
        }
    }
    fn gpio_write(&mut self, _token: u32, _level: Level) -> Result<(), HalError> {
        Ok(())
    }
    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        self.closed.push(token);
        Ok(())
    }
}

#[test]
fn a_failing_open_releases_the_pin() {
    let target = &ARDUINO_TARGETS[0];
    let pin = target
        .digital_pins
        .iter()
        .find(|d| d.supports_output)
        .unwrap()
        .pin;
    let mut board = ArduinoBoard::new(
        target,
        Recorder {
            fail_open: true,
            ..Recorder::default()
        },
    )
    .unwrap();
    assert_eq!(
        board.gpio_open(u16::from(pin), GpioMode::Output),
        Err(HalError::BoardFault)
    );
    assert_eq!(board.backend().opened, [pin]);
    assert_eq!(board.backend().closed, [u32::from(pin)]);
}

#[test]
fn fault_stop_undrives_every_pin_but_a_serial_link() {
    let mut spared = 0;
    for target in ARDUINO_TARGETS.iter() {
        let mut board = ArduinoBoard::new(target, Recorder::default()).unwrap();
        board.fault_stop();
        let spare = serial_transport_on_d0_d1(target);
        spared += usize::from(spare);
        let expected: Vec<u32> = target
            .digital_pins
            .iter()
            .filter(|d| d.supports_input || d.supports_output)
            .filter(|d| !(spare && d.pin <= 1))
            .map(|d| u32::from(d.pin))
            .collect();
        assert_eq!(board.backend().closed, expected, "{}", target.board_id);
        assert!(!expected.is_empty(), "{}", target.board_id);
    }
    assert_eq!(spared, 4, "the four boards whose link is on D0/D1");
}
