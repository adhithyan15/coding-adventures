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
//! Writing 0 is the safe state: an input, no pull, no peripheral, which is
//! how every board comes out of reset.
//!
//! ## Latch before direction
//!
//! Opening an output must not drive it (BVM26): an active-low load would
//! light until the first write. So [`configure`] leaves an output pin as an
//! input and only records the claim in [`WifiPinClaims`]; the first
//! [`write`] sets the level and the direction in **one** register write.
//!
//! ```text
//!   open(output)   PFS = 0              undriven, claim recorded
//!   write(high)    PFS = PDR | PODR     driven high, never low on the way
//!   write(low)     PFS = PDR
//!   close          PFS = 0              undriven, claim forgotten
//! ```
//!
//! Opening and releasing take a pin from whatever peripheral had it (the
//! bootloader leaves D13 on a timer) in two writes, as the hardware manual
//! orders them: first `PMR` to 0 with `PSEL` unchanged (and the pin not
//! driven), then `PSEL` and everything else.
//!
//! The registers are reached through [`PfsRegisters`], so these functions
//! run on the host against a fake that can refuse writes or hold a pin at a
//! level. Each change is read back, every bit but the input level: a board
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
/// `PFS` bit 16: a peripheral owns the pin.
pub const PFS_PMR: u32 = 1 << 16;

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

/// Which pins are open as outputs: a bit a pin. The register cannot say,
/// because an output not yet written is still an input.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WifiPinClaims {
    outputs: u32,
}

impl WifiPinClaims {
    pub const fn new() -> Self {
        Self { outputs: 0 }
    }

    fn set(&mut self, pin: u8, output: bool) {
        // `port_of` has bounded `pin` below 20 before this is called.
        if output {
            self.outputs |= 1 << pin;
        } else {
            self.outputs &= !(1 << pin);
        }
    }

    fn is_output(&self, pin: u8) -> bool {
        self.outputs.checked_shr(u32::from(pin)).unwrap_or(0) & 1 != 0
    }
}

/// Write `value` and check that the whole register, bar the input level,
/// took it.
fn settle(
    registers: &mut impl PfsRegisters,
    (port, bit): (u8, u8),
    value: u32,
) -> Result<(), HalError> {
    registers.write_pfs(port, bit, value);
    if registers.read_pfs(port, bit) & !PFS_PIDR == value {
        Ok(())
    } else {
        Err(HalError::BoardFault)
    }
}

/// Take the pin from any peripheral, then give it `value`.
fn repurpose(
    registers: &mut impl PfsRegisters,
    at @ (port, bit): (u8, u8),
    value: u32,
) -> Result<(), HalError> {
    let held = registers.read_pfs(port, bit);
    registers.write_pfs(port, bit, held & !(PFS_PMR | PFS_PDR | PFS_PIDR));
    settle(registers, at, value)
}

/// Open `pin` in `mode`. An output is not driven until its first [`write`].
pub fn configure(
    registers: &mut impl PfsRegisters,
    claims: &mut WifiPinClaims,
    pin: u8,
    mode: GpioMode,
) -> Result<(), HalError> {
    wifi_firmware::gpio_configure(pin, mode)?;
    let at = port_of(pin)?;
    claims.set(pin, false);
    let value = match mode {
        GpioMode::Input | GpioMode::Output => 0,
        GpioMode::InputPullup => PFS_PCR,
        GpioMode::InputPulldown => return Err(HalError::UnsupportedMode),
    };
    repurpose(registers, at, value)?;
    claims.set(pin, mode == GpioMode::Output);
    Ok(())
}

/// Drive a pin opened as an output. Any other is refused, not latched.
pub fn write(
    registers: &mut impl PfsRegisters,
    claims: &WifiPinClaims,
    pin: u8,
    level: Level,
) -> Result<(), HalError> {
    let at = port_of(pin)?;
    wifi_firmware::gpio_write(pin, claims.is_output(pin))?;
    let latch = match level {
        Level::Low => 0,
        Level::High => PFS_PODR,
    };
    // Level and direction together.
    settle(registers, at, PFS_PDR | latch)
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

/// Return `pin` to the safe state. Harmless on a pin never opened. The claim
/// is forgotten first, so a release that fails leaves nothing to drive with.
pub fn release(
    registers: &mut impl PfsRegisters,
    claims: &mut WifiPinClaims,
    pin: u8,
) -> Result<(), HalError> {
    let at = port_of(pin)?;
    claims.set(pin, false);
    repurpose(registers, at, 0)
}
