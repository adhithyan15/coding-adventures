//! # The Arduino port's release contract (BVM22, "Run-time faults and release")
//!
//! | situation                    | what the backend must see                       |
//! |------------------------------|-------------------------------------------------|
//! | `gpio_open` that fails       | the pin closed (undriven), then the error       |
//! | `fault_stop()`               | every pin with a mode closed; D0 and D1 on a board whose host link is the serial bridge there have none |
//! | `gpio_open` of D0/D1 there   | refused, the backend never told                 |
//! | any release of what was never opened | `Ok`                                    |

use board_vm_arduino::{serial_transport_on_d0_d1, ArduinoBackend, ArduinoBoard, ARDUINO_TARGETS};
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level};

#[derive(Default)]
struct Recorder {
    opened: Vec<u8>,
    closed: Vec<u32>,
    fail_open: bool,
    /// Every `gpio_close` fails (after being recorded).
    fail_close: bool,
}

impl ArduinoBackend for Recorder {
    fn gpio_open(&mut self, pin: u8, _mode: GpioMode) -> Result<u32, HalError> {
        self.opened.push(pin);
        if self.fail_open {
            // Not BoardFault: a failed open whose close succeeds returns the
            // open's own error, which must be told apart from the BoardFault
            // a failed close turns it into.
            Err(HalError::ResourceBusy)
        } else {
            Ok(u32::from(pin))
        }
    }
    fn gpio_write(&mut self, _token: u32, _level: Level) -> Result<(), HalError> {
        Ok(())
    }
    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        self.closed.push(token);
        if self.fail_close {
            Err(HalError::BoardFault)
        } else {
            Ok(())
        }
    }

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        Ok(self.now_ms())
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
        Err(HalError::ResourceBusy)
    );
    assert_eq!(board.backend().opened, [pin]);
    assert_eq!(board.backend().closed, [u32::from(pin)]);
}

#[test]
fn fault_stop_undrives_every_pin_but_a_serial_link() {
    let mut spared = 0;
    for target in ARDUINO_TARGETS.iter() {
        let mut board = ArduinoBoard::new(target, Recorder::default()).unwrap();
        assert!(board.fault_stop(), "every close succeeded");
        let spare = serial_transport_on_d0_d1(target);
        spared += usize::from(spare);
        let expected: Vec<u32> = target
            .digital_pins
            .iter()
            .filter(|d| d.supports_input || d.supports_output)
            .map(|d| u32::from(d.pin))
            .collect();
        assert_eq!(board.backend().closed, expected, "{}", target.board_id);
        if spare {
            assert!(!expected.contains(&0) && !expected.contains(&1));
        }
        assert!(!expected.is_empty(), "{}", target.board_id);
    }
    assert_eq!(spared, 4, "the four boards whose link is on D0/D1");
}

const MODES: [GpioMode; 4] = [
    GpioMode::Input,
    GpioMode::Output,
    GpioMode::InputPullup,
    GpioMode::InputPulldown,
];

/// BVM22, "Transport pins have no mode": where the host link is the serial
/// bridge on D0 and D1, the table gives them no mode, so no program opens
/// them; where it is not, they are ordinary pins.
#[test]
fn the_serial_link_pins_cannot_be_opened() {
    for target in ARDUINO_TARGETS.iter() {
        let link = serial_transport_on_d0_d1(target);
        for pin in [0u8, 1] {
            let descriptor = target.digital_pins.iter().find(|d| d.pin == pin).unwrap();
            let has_mode = descriptor.supports_input || descriptor.supports_output;
            assert_eq!(has_mode, !link, "{} D{pin}", target.board_id);
            for mode in MODES {
                let mut board = ArduinoBoard::new(target, Recorder::default()).unwrap();
                let answer = board.gpio_open(u16::from(pin), mode);
                if link {
                    assert_eq!(answer, Err(HalError::UnsupportedMode));
                    assert!(board.backend().opened.is_empty());
                }
            }
        }
    }
}

/// The release contract (`BoardHal`'s docs): releasing what this board never
/// opened or drove is `Ok`.
#[test]
fn releasing_what_was_never_opened_succeeds() {
    for target in ARDUINO_TARGETS.iter() {
        let mut board = ArduinoBoard::new(target, Recorder::default()).unwrap();
        for pin in 0..=u16::from(u8::MAX) {
            assert_eq!(board.pwm_release(pin), Ok(()), "{}", target.board_id);
            assert_eq!(board.dac_release(pin), Ok(()), "{}", target.board_id);
        }
        assert_eq!(board.led_matrix_release(), Ok(()));
        for token in [0, 1, u32::MAX] {
            assert_eq!(board.i2c_close(token), Ok(()));
            assert_eq!(board.spi_close(token), Ok(()));
            assert_eq!(board.uart_close(token), Ok(()));
            assert_eq!(board.can_close(token), Ok(()));
        }
        for descriptor in target.digital_pins {
            assert_eq!(board.gpio_close(u32::from(descriptor.pin)), Ok(()));
        }
    }
}

/// A failing open whose own close fails too may leave its pin driven with
/// no token to record it: the HAL runs its fault-stop hook and answers
/// `BoardFault`.
#[test]
fn a_failing_open_whose_close_fails_stops_every_pin() {
    for target in ARDUINO_TARGETS.iter() {
        let mut stopped = ArduinoBoard::new(target, Recorder::default()).unwrap();
        stopped.fault_stop();
        // A hook whose closes fail still tries them all, and says so.
        let mut failing = ArduinoBoard::new(
            target,
            Recorder {
                fail_close: true,
                ..Recorder::default()
            },
        )
        .unwrap();
        assert!(!failing.fault_stop());
        assert_eq!(failing.backend().closed, stopped.backend().closed);
        let mut board = ArduinoBoard::new(
            target,
            Recorder {
                fail_open: true,
                fail_close: true,
                ..Recorder::default()
            },
        )
        .unwrap();
        let pin = target
            .digital_pins
            .iter()
            .find(|d| d.supports_output)
            .unwrap()
            .pin;
        assert_eq!(
            board.gpio_open(u16::from(pin), GpioMode::Output),
            Err(HalError::BoardFault),
            "{}",
            target.board_id
        );
        let mut expected = vec![u32::from(pin)];
        expected.extend(stopped.backend().closed.iter().copied());
        assert_eq!(board.backend().closed, expected, "{}", target.board_id);
    }
}
