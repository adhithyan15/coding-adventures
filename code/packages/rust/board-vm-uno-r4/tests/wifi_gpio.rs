//! The Uno R4 WiFi's digital pins against a fake of the pin function select
//! registers: the pin table, every mode, and each way a register can fail to
//! take a write.

use board_vm_runtime::{GpioMode, HalError, Level};
use board_vm_uno_r4::wifi_gpio::{self, PfsRegisters, WifiPinClaims, WIFI_PIN_PORTS};

/// Bits of a pin function select register, from the RA4M1 manual. Written
/// out here so that the module's constants are checked, not trusted.
const PODR: u32 = 0x01;
const PIDR: u32 = 0x02;
const PDR: u32 = 0x04;
const PCR: u32 = 0x10;
/// A peripheral function (the bootloader's PWM on D13): PSEL and PMR.
const PSEL: u32 = 0x0200_0000;
const PMR: u32 = 0x0001_0000;
/// Drive strength: a bit no call here sets.
const DSCR: u32 = 0x0400;

#[derive(Default)]
struct Fake {
    /// Indexed by port then bit.
    pfs: [[u32; 16]; 10],
    /// What the outside world holds a pin at.
    wired: [[Option<bool>; 16]; 10],
    /// Writes are dropped, as with the write protection left on.
    protected: bool,
    /// Bits the register holds on to whatever is written.
    sticky: u32,
    writes: Vec<(u8, u8, u32)>,
}

impl PfsRegisters for Fake {
    fn read_pfs(&mut self, port: u8, bit: u8) -> u32 {
        let (port, bit) = (usize::from(port), usize::from(bit));
        let held = self.pfs[port][bit];
        // An output drives its own level; an input follows the wire, and
        // a floating one with the pull-up reads high.
        let level = if held & PDR != 0 {
            held & PODR != 0
        } else {
            self.wired[port][bit].unwrap_or(held & PCR != 0)
        };
        (held & !PIDR) | if level { PIDR } else { 0 }
    }

    fn write_pfs(&mut self, port: u8, bit: u8, value: u32) {
        self.writes.push((port, bit, value));
        if !self.protected {
            let held = &mut self.pfs[usize::from(port)][usize::from(bit)];
            *held = value | (*held & self.sticky);
        }
    }
}

/// D0 to D19 as `variants/UNOWIFIR4/variant.cpp` of the Arduino Renesas core
/// 1.5.3 maps them (`BSP_IO_PORT_0p_PIN_bb`).
const PINS: [(u8, (u8, u8)); 20] = [
    (0, (3, 1)),
    (1, (3, 2)),
    (2, (1, 4)),
    (3, (1, 5)),
    (4, (1, 6)),
    (5, (1, 7)),
    (6, (1, 11)),
    (7, (1, 12)),
    (8, (3, 4)),
    (9, (3, 3)),
    (10, (1, 3)),
    (11, (4, 11)),
    (12, (4, 10)),
    (13, (1, 2)),
    (14, (0, 14)),
    (15, (0, 0)),
    (16, (0, 1)),
    (17, (0, 2)),
    (18, (1, 1)),
    (19, (1, 0)),
];

/// The LED matrix's pins (D28 to D38), which no header pin may share.
const MATRIX: [(u8, u8); 11] = [
    (0, 3),
    (0, 4),
    (0, 11),
    (0, 12),
    (0, 13),
    (0, 15),
    (2, 4),
    (2, 5),
    (2, 6),
    (2, 12),
    (2, 13),
];

#[test]
fn the_pin_table_is_the_boards() {
    for (pin, at) in PINS {
        assert_eq!(WIFI_PIN_PORTS[usize::from(pin)], at, "D{pin}");
        assert!(!MATRIX.contains(&at), "D{pin} is a matrix pin");
    }
    assert_eq!(WIFI_PIN_PORTS.len(), PINS.len());
}

/// One board: its registers and what is claimed on it.
#[derive(Default)]
struct Board {
    fake: Fake,
    claims: WifiPinClaims,
}

impl Board {
    fn open(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError> {
        wifi_gpio::configure(&mut self.fake, &mut self.claims, pin, mode)
    }
    fn set(&mut self, pin: u8, level: Level) -> Result<(), HalError> {
        wifi_gpio::write(&mut self.fake, &self.claims, pin, level)
    }
    fn get(&mut self, pin: u8) -> Result<Level, HalError> {
        wifi_gpio::read(&mut self.fake, pin)
    }
    fn close(&mut self, pin: u8) -> Result<(), HalError> {
        wifi_gpio::release(&mut self.fake, &mut self.claims, pin)
    }
}

#[test]
fn opening_drops_the_peripheral_first_and_then_the_rest() {
    for (pin, (port, bit)) in PINS {
        for (mode, value) in [
            (GpioMode::Input, 0),
            (GpioMode::Output, 0),
            (GpioMode::InputPullup, PCR),
        ] {
            let mut board = Board::default();
            // Left driven by a peripheral, as the bootloader leaves D13.
            board.fake.pfs[usize::from(port)][usize::from(bit)] = PSEL | PMR | PDR | PODR;
            assert_eq!(board.open(pin, mode), Ok(()));
            assert_eq!(
                board.fake.writes,
                [(port, bit, PSEL | PODR), (port, bit, value)],
                "D{pin} {mode:?}"
            );
        }
    }
}

/// Latch before direction: an open output is not driven, and the first write
/// goes straight to its level in one register write.
#[test]
fn an_output_is_not_driven_until_its_first_write() {
    for (pin, (port, bit)) in PINS {
        for (level, latch) in [(Level::High, PODR), (Level::Low, 0)] {
            let mut board = Board::default();
            board.open(pin, GpioMode::Output).unwrap();
            assert!(
                board.fake.writes.iter().all(|&(_, _, v)| v & PDR == 0),
                "D{pin}: driven at open"
            );
            board.fake.writes.clear();
            assert_eq!(board.set(pin, level), Ok(()));
            assert_eq!(board.fake.writes, [(port, bit, PDR | latch)], "D{pin}");
            assert_eq!(board.get(pin), Ok(level));
        }
    }
}

#[test]
fn an_output_drives_and_an_input_samples() {
    for (pin, (port, bit)) in PINS {
        let (p, b) = (usize::from(port), usize::from(bit));
        let mut board = Board::default();
        board.open(pin, GpioMode::Output).unwrap();
        for level in [Level::High, Level::Low, Level::High] {
            assert_eq!(board.set(pin, level), Ok(()));
            assert_eq!(board.get(pin), Ok(level));
        }

        board.open(pin, GpioMode::InputPullup).unwrap();
        assert_eq!(board.get(pin), Ok(Level::High));
        board.fake.wired[p][b] = Some(false);
        assert_eq!(board.get(pin), Ok(Level::Low));
        board.fake.wired[p][b] = Some(true);
        board.open(pin, GpioMode::Input).unwrap();
        assert_eq!(board.get(pin), Ok(Level::High));

        // An input is not written: no register write at all.
        let writes = board.fake.writes.len();
        assert_eq!(board.set(pin, Level::High), Err(HalError::UnsupportedMode));
        assert_eq!(board.fake.writes.len(), writes);

        board.open(pin, GpioMode::Output).unwrap();
        board.set(pin, Level::High).unwrap();
        assert_eq!(board.close(pin), Ok(()));
        assert_eq!(board.fake.pfs[p][b], 0);
        // Closed, the claim is gone with it.
        assert_eq!(board.set(pin, Level::High), Err(HalError::UnsupportedMode));
    }
}

#[test]
fn a_pin_or_mode_the_board_has_not_is_refused_without_a_write() {
    let mut board = Board::default();
    for pin in 20..=u8::MAX {
        for result in [
            board.open(pin, GpioMode::Output),
            board.set(pin, Level::High),
            board.get(pin).map(drop),
            board.close(pin),
        ] {
            assert_eq!(result, Err(HalError::InvalidPin), "{pin}");
        }
    }
    for pin in 0..20 {
        assert_eq!(
            board.open(pin, GpioMode::InputPulldown),
            Err(HalError::UnsupportedMode)
        );
    }
    assert!(board.fake.writes.is_empty());
}

/// Inject a register that will not take writes, check each call that changes
/// the pin says so, then let writes through and check the same calls work.
#[test]
fn a_write_the_register_does_not_take_is_a_board_fault_and_recovers() {
    let mut board = Board::default();
    board.fake.pfs[1][4] = PMR;
    board.fake.protected = true;
    assert_eq!(board.open(2, GpioMode::Output), Err(HalError::BoardFault));
    assert_eq!(
        board.open(2, GpioMode::InputPullup),
        Err(HalError::BoardFault)
    );
    // A failed open claims nothing.
    assert_eq!(board.set(2, Level::High), Err(HalError::UnsupportedMode));
    board.fake.protected = false;
    board.open(2, GpioMode::Output).unwrap();
    board.fake.protected = true;
    assert_eq!(board.set(2, Level::High), Err(HalError::BoardFault));
    board.fake.protected = false;
    board.set(2, Level::High).unwrap();
    board.fake.protected = true;
    assert_eq!(board.close(2), Err(HalError::BoardFault));
    // A release that failed leaves nothing claimed to drive with.
    assert_eq!(board.set(2, Level::Low), Err(HalError::UnsupportedMode));
    board.fake.protected = false;
    assert_eq!(board.close(2), Ok(()));
}

/// The claim is made only by an open that took. A write after a failed open
/// reaches a register that would now accept it, and must not.
#[test]
fn a_failed_open_leaves_nothing_to_drive_with() {
    for (pin, (port, bit)) in PINS {
        let mut board = Board::default();
        // The peripheral stays on the pin: the open cannot take.
        board.fake.pfs[usize::from(port)][usize::from(bit)] = PMR;
        board.fake.protected = true;
        assert_eq!(board.open(pin, GpioMode::Output), Err(HalError::BoardFault));
        board.fake.protected = false;
        board.fake.writes.clear();
        assert_eq!(
            board.set(pin, Level::High),
            Err(HalError::UnsupportedMode),
            "D{pin}"
        );
        assert!(board.fake.writes.is_empty(), "D{pin}");
    }
}

/// The check is of the whole register: a bit that stays set where 0 was
/// written is a fault, even one that is neither direction nor pull.
#[test]
fn a_bit_that_will_not_clear_is_a_board_fault() {
    for stuck in [PSEL, PMR, DSCR, PCR, PODR] {
        let mut board = Board::default();
        board.fake.pfs[1][4] = stuck;
        board.fake.sticky = stuck;
        assert_eq!(board.open(2, GpioMode::Input), Err(HalError::BoardFault));
        assert_eq!(board.close(2), Err(HalError::BoardFault), "{stuck:#x}");
        board.fake.sticky = 0;
        assert_eq!(board.close(2), Ok(()));
        assert_eq!(board.open(2, GpioMode::Input), Ok(()));
    }
}
