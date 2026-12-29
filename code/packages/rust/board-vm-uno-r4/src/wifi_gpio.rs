//! # Digital pins on the Uno R4 WiFi, one register each
//!
//! The RA4M1 gives every pin its own **pin function select** register
//! (`PmnPFS`: port `m`, bit `n`), and that one register is enough to do
//! everything a digital pin does:
//!
//! ```text
//!   bit 16  PMR    1 = a peripheral (PWM, I2C, ...) owns the pin
//!   bit 15  ASEL   1 = analog
//!   bit  4  PCR    1 = pull-up on        (the RA4M1 has no pull-down)
//!   bit  2  PDR    1 = output
//!   bit  1  PIDR   the level on the pin  (read only)
//!   bit  0  PODR   the level to drive    (used when PDR = 1)
//! ```
//!
//! So opening a pin writes the **whole** register: whatever peripheral the
//! pin was last given to (the bootloader leaves D13 on a timer) is taken
//! away in the same write. Writing 0 is the safe state: an input, no pull,
//! no peripheral, which is how every board comes out of reset.
//!
//! The registers are reached through [`PfsRegisters`], so these functions
//! run on the host against a fake that can refuse writes or hold a pin at a
//! level. Each write that changes what a pin **is** is read back: a board
//! that did not take it answers `BoardFault`, never a silent success.
//!
//! ## Which pins
//!
//! [`WIFI_PIN_PORTS`] is D0 to D19, copied from `g_pin_cfg` in the Arduino
//! Renesas core 1.5.3, `variants/UNOWIFIR4/variant.cpp`. Nothing else on the
//! chip is reachable by pin number: not the USB switch (D21), not the link
//! to the WiFi module (D24, D25), not the Qwiic lines (D26, D27, reached
//! only as I2C bus 1), and not the LED matrix (D28 to D38).

use board_vm_runtime::{GpioMode, HalError, Level};

use crate::wifi_firmware;

/// `PFS` bit 0: the level an output drives.
pub const PFS_PODR: u32 = 1 << 0;
/// `PFS` bit 1: the level on the pin.
pub const PFS_PIDR: u32 = 1 << 1;
/// `PFS` bit 2: the pin is an output.
pub const PFS_PDR: u32 = 1 << 2;
/// `PFS` bit 4: the pull-up is on.
pub const PFS_PCR: u32 = 1 << 4;

/// `(port, bit)` of D0 to D19, indexed by Arduino pin number.
pub const WIFI_PIN_PORTS: [(u8, u8); 20] = [
    (3, 1),  // D0
    (3, 2),  // D1
    (1, 4),  // D2
    (1, 5),  // D3
    (1, 6),  // D4
    (1, 7),  // D5
    (1, 11), // D6
    (1, 12), // D7
    (3, 4),  // D8
    (3, 3),  // D9
    (1, 3),  // D10
    (4, 11), // D11
    (4, 10), // D12
    (1, 2),  // D13, the LED
    (0, 14), // A0 / D14
    (0, 0),  // A1 / D15
    (0, 1),  // A2 / D16
    (0, 2),  // A3 / D17
    (1, 1),  // A4 / D18, SDA
    (1, 0),  // A5 / D19, SCL
];

/// The pin function select registers. A write is expected to lift the
/// register write protection around itself.
pub trait PfsRegisters {
    fn read_pfs(&mut self, port: u8, bit: u8) -> u32;
    fn write_pfs(&mut self, port: u8, bit: u8, value: u32);
}

fn port_of(pin: u8) -> Result<(u8, u8), HalError> {
    WIFI_PIN_PORTS
        .get(usize::from(pin))
        .copied()
        .ok_or(HalError::InvalidPin)
}

/// Write `value` and check that the bits under `check` took.
fn settle(
    registers: &mut impl PfsRegisters,
    (port, bit): (u8, u8),
    value: u32,
    check: u32,
) -> Result<(), HalError> {
    registers.write_pfs(port, bit, value);
    if registers.read_pfs(port, bit) & check == value & check {
        Ok(())
    } else {
        Err(HalError::BoardFault)
    }
}

/// Open `pin` in `mode`. An output starts low.
pub fn configure(
    registers: &mut impl PfsRegisters,
    pin: u8,
    mode: GpioMode,
) -> Result<(), HalError> {
    wifi_firmware::gpio_configure(pin, mode)?;
    let value = match mode {
        GpioMode::Input => 0,
        GpioMode::Output => PFS_PDR,
        GpioMode::InputPullup => PFS_PCR,
        GpioMode::InputPulldown => return Err(HalError::UnsupportedMode),
    };
    settle(registers, port_of(pin)?, value, PFS_PDR | PFS_PCR)
}

/// Drive an output. A pin that is not one is refused, not latched.
pub fn write(registers: &mut impl PfsRegisters, pin: u8, level: Level) -> Result<(), HalError> {
    let (port, bit) = port_of(pin)?;
    let held = registers.read_pfs(port, bit);
    wifi_firmware::gpio_write(pin, held & PFS_PDR != 0)?;
    let value = match level {
        Level::Low => held & !(PFS_PODR | PFS_PIDR),
        Level::High => (held & !PFS_PIDR) | PFS_PODR,
    };
    settle(registers, (port, bit), value, PFS_PODR)
}

/// Sample the level on the pin, whichever way it is set.
pub fn read(registers: &mut impl PfsRegisters, pin: u8) -> Result<Level, HalError> {
    wifi_firmware::gpio_read(pin, || {
        let (port, bit) = port_of(pin)?;
        Ok(if registers.read_pfs(port, bit) & PFS_PIDR == 0 {
            Level::Low
        } else {
            Level::High
        })
    })
}

/// Return `pin` to the safe state. Harmless on a pin never opened.
pub fn release(registers: &mut impl PfsRegisters, pin: u8) -> Result<(), HalError> {
    settle(registers, port_of(pin)?, 0, PFS_PDR | PFS_PCR)
}
