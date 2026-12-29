//! The line traits: what an image implements over its chip HAL.
//!
//! Each operation is one small act, so a fake can fail exactly one of them, or
//! let it take effect and *then* report failure (the harder case: the caller
//! must not assume an error means nothing happened).

/// A line call did not do what was asked, or cannot say whether it did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineFault;

/// The internal resistor of an input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pull {
    None,
    Up,
    Down,
}

pub trait GpioLines {
    /// Set the level the pin will drive once its output is enabled.
    fn set_latch(&mut self, pin: u8, high: bool) -> Result<(), LineFault>;
    fn enable_output(&mut self, pin: u8) -> Result<(), LineFault>;
    fn configure_input(&mut self, pin: u8, pull: Pull) -> Result<(), LineFault>;
    /// The level at the pad, for an input or a driven output.
    fn read_level(&mut self, pin: u8) -> Result<bool, LineFault>;
    /// The safe state: input, no pull, output disabled, no peripheral.
    fn disconnect(&mut self, pin: u8) -> Result<(), LineFault>;
}

/// Why an I2C transfer failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum I2cFault {
    /// Nobody answered, or a byte was refused. The bus itself is fine.
    Nack,
    Arbitration,
    Timeout,
    Other,
}

/// The I2C peripheral, open-drain only. Each transfer is given its deadline;
/// the image passes it to the HAL's own timeout.
pub trait I2cLine {
    fn enable(&mut self, bus: u8, sda: u8, scl: u8) -> Result<(), LineFault>;
    fn write(
        &mut self,
        bus: u8,
        address: u8,
        bytes: &[u8],
        deadline_us: u32,
    ) -> Result<(), I2cFault>;
    fn read(
        &mut self,
        bus: u8,
        address: u8,
        out: &mut [u8],
        deadline_us: u32,
    ) -> Result<(), I2cFault>;
    fn write_read(
        &mut self,
        bus: u8,
        address: u8,
        bytes: &[u8],
        out: &mut [u8],
        deadline_us: u32,
    ) -> Result<(), I2cFault>;
    /// Stop the peripheral and undrive both pins.
    fn disable(&mut self, bus: u8) -> Result<(), LineFault>;
}

/// The two bus pins by hand, for recovery. There is deliberately **no way to
/// drive a line high**: a line is pulled low or let go, so two drivers can
/// never fight.
pub trait I2cPins {
    /// Take the pins away from the peripheral.
    fn detach(&mut self, bus: u8) -> Result<(), LineFault>;
    fn drive_scl_low(&mut self, bus: u8) -> Result<(), LineFault>;
    fn release_scl(&mut self, bus: u8) -> Result<(), LineFault>;
    fn drive_sda_low(&mut self, bus: u8) -> Result<(), LineFault>;
    fn release_sda(&mut self, bus: u8) -> Result<(), LineFault>;
    fn read_sda(&mut self, bus: u8) -> Result<bool, LineFault>;
    fn read_scl(&mut self, bus: u8) -> Result<bool, LineFault>;
    /// Give the pins back and initialise the peripheral again.
    fn attach(&mut self, bus: u8) -> Result<(), LineFault>;
}

pub trait AdcLine {
    fn start(&mut self, pin: u8) -> Result<(), LineFault>;
    /// `Ok(None)` while the conversion is still running.
    fn poll(&mut self) -> Result<Option<u16>, LineFault>;
}

pub trait PwmLines {
    /// `counts` runs from 0 (always off) to 65536 (always on).
    fn set_duty(&mut self, channel: u8, counts: u32) -> Result<(), LineFault>;
    fn attach_channel(&mut self, channel: u8, pin: u8) -> Result<(), LineFault>;
    fn detach_channel(&mut self, channel: u8, pin: u8) -> Result<(), LineFault>;
}

pub trait Clock {
    /// Microseconds since boot.
    fn now_us(&self) -> u64;
    fn pause_us(&mut self, microseconds: u32);
}

/// The per-call guard: a hardware timer that resets the board if a line call
/// hangs. BVM28 step E4 implements it over a chip timer.
pub trait CallGuard {
    fn arm(&mut self, milliseconds: u32) -> Result<(), LineFault>;
    fn disarm(&mut self) -> Result<(), LineFault>;
}

/// The host link, where it needs attention from the program's own thread.
///
/// USB needs its stack polled; a UART filled by an interrupt needs nothing.
/// The backend calls this from every wait it owns, so no gap between calls is
/// longer than one millisecond while it sleeps, converts or recovers a bus.
/// A blocking I2C transfer is the exception: the backend cannot run during it,
/// so a link that must not wait that long also needs an interrupt.
///
/// It cannot fail: a lost link is the stream's to notice, and must not fault
/// a running program.
pub trait LinkPoll {
    fn poll_link(&mut self);
}

/// The image's watchdog, armed at boot.
pub trait Watchdog {
    fn feed(&mut self) -> Result<(), LineFault>;
}
