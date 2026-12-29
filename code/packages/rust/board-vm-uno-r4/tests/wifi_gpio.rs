//! The Uno R4 WiFi's digital pins against a fake of the pin function select
//! registers: the pin table, every mode, and each way a register can fail to
//! take a write.

use board_vm_runtime::{GpioMode, HalError, Level};
use board_vm_uno_r4::wifi_gpio::{self, PfsRegisters, WIFI_PIN_PORTS};

/// Bits of a pin function select register, from the RA4M1 manual. Written
/// out here so that the module's constants are checked, not trusted.
const PODR: u32 = 0x01;
const PIDR: u32 = 0x02;
const PDR: u32 = 0x04;
const PCR: u32 = 0x10;
/// A peripheral function (the bootloader's PWM on D13): PSEL and PMR.
const PERIPHERAL: u32 = 0x0201_0000;

#[derive(Default)]
struct Fake {
    /// Indexed by port then bit.
    pfs: [[u32; 16]; 10],
    /// What the outside world holds a pin at.
    wired: [[Option<bool>; 16]; 10],
    /// Writes are dropped, as with the write protection left on.
    protected: bool,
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
            self.pfs[usize::from(port)][usize::from(bit)] = value;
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

#[test]
fn every_mode_writes_the_whole_register_of_its_own_pin() {
    for (pin, (port, bit)) in PINS {
        for (mode, value) in [
            (GpioMode::Input, 0),
            (GpioMode::Output, PDR),
            (GpioMode::InputPullup, PCR),
        ] {
            let mut fake = Fake::default();
            // Left on a peripheral, as the bootloader leaves D13.
            fake.pfs[usize::from(port)][usize::from(bit)] = PERIPHERAL | PODR;
            assert_eq!(wifi_gpio::configure(&mut fake, pin, mode), Ok(()));
            assert_eq!(fake.writes, [(port, bit, value)], "D{pin} {mode:?}");
        }
    }
}

#[test]
fn an_output_drives_and_an_input_samples() {
    for (pin, (port, bit)) in PINS {
        let (p, b) = (usize::from(port), usize::from(bit));
        let mut fake = Fake::default();
        wifi_gpio::configure(&mut fake, pin, GpioMode::Output).unwrap();
        for level in [Level::High, Level::Low] {
            assert_eq!(wifi_gpio::write(&mut fake, pin, level), Ok(()));
            assert_eq!(wifi_gpio::read(&mut fake, pin), Ok(level));
        }

        wifi_gpio::configure(&mut fake, pin, GpioMode::InputPullup).unwrap();
        assert_eq!(wifi_gpio::read(&mut fake, pin), Ok(Level::High));
        fake.wired[p][b] = Some(false);
        assert_eq!(wifi_gpio::read(&mut fake, pin), Ok(Level::Low));
        fake.wired[p][b] = Some(true);
        wifi_gpio::configure(&mut fake, pin, GpioMode::Input).unwrap();
        assert_eq!(wifi_gpio::read(&mut fake, pin), Ok(Level::High));

        // An input is not written: no register write at all.
        let writes = fake.writes.len();
        assert_eq!(
            wifi_gpio::write(&mut fake, pin, Level::High),
            Err(HalError::UnsupportedMode)
        );
        assert_eq!(fake.writes.len(), writes);

        assert_eq!(wifi_gpio::release(&mut fake, pin), Ok(()));
        assert_eq!(fake.pfs[p][b], 0);
    }
}

#[test]
fn a_pin_or_mode_the_board_has_not_is_refused_without_a_write() {
    let mut fake = Fake::default();
    for pin in 20..=u8::MAX {
        for result in [
            wifi_gpio::configure(&mut fake, pin, GpioMode::Output),
            wifi_gpio::write(&mut fake, pin, Level::High),
            wifi_gpio::read(&mut fake, pin).map(drop),
            wifi_gpio::release(&mut fake, pin),
        ] {
            assert_eq!(result, Err(HalError::InvalidPin), "{pin}");
        }
    }
    for pin in 0..20 {
        assert_eq!(
            wifi_gpio::configure(&mut fake, pin, GpioMode::InputPulldown),
            Err(HalError::UnsupportedMode)
        );
    }
    assert!(fake.writes.is_empty());
}

/// Inject a register that will not take writes, check each call that changes
/// the pin says so, then let writes through and check the same calls work.
#[test]
fn a_write_the_register_does_not_take_is_a_board_fault_and_recovers() {
    let mut fake = Fake {
        protected: true,
        ..Fake::default()
    };
    assert_eq!(
        wifi_gpio::configure(&mut fake, 2, GpioMode::Output),
        Err(HalError::BoardFault)
    );
    assert_eq!(
        wifi_gpio::configure(&mut fake, 2, GpioMode::InputPullup),
        Err(HalError::BoardFault)
    );
    fake.protected = false;
    wifi_gpio::configure(&mut fake, 2, GpioMode::Output).unwrap();
    fake.protected = true;
    assert_eq!(
        wifi_gpio::write(&mut fake, 2, Level::High),
        Err(HalError::BoardFault)
    );
    assert_eq!(wifi_gpio::release(&mut fake, 2), Err(HalError::BoardFault));
    fake.protected = false;
    assert_eq!(wifi_gpio::write(&mut fake, 2, Level::High), Ok(()));
    assert_eq!(wifi_gpio::release(&mut fake, 2), Ok(()));
}
