//! A switch on a GPIO pin (BVM26, `button`).
//!
//! A button is a gap in a wire. Pressing it closes the gap. To read it the
//! pin must have somewhere to rest while the gap is open, which is what the
//! pull resistor is for:
//!
//! ```text
//!   pull up     the pin rests high; the switch connects it to ground
//!               -> pressed reads LOW   -> active = Low
//!   pull down   the pin rests low; the switch connects it to the supply
//!               -> pressed reads HIGH  -> active = High
//! ```
//!
//! Both are the caller's to say: the pull when the pin is claimed, the
//! polarity here. Neither has a default.
//!
//! **A polled button misses a press shorter than the poll period.** Each
//! `read` is one look.
//!
//! Nothing stays claimed on the board between calls, so `close` sends
//! nothing.

use crate::driver::{Channel, Reading};
use crate::emit::PinProgram;
use crate::error::{DeviceError, ErrorKind};
use crate::plan::{PinGrant, PinMode, Pull};
use crate::session::{BoardLink, Clock, RunMode, Session, Value};

/// The level that means "on" or "pressed".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Active {
    High,
    Low,
}

impl Active {
    /// Whether this level is the active one; also the level for `on`.
    pub(crate) fn matches(self, high: bool) -> bool {
        high == (self == Self::High)
    }
}

/// A switch bound to the one input pin it was granted.
#[derive(Debug)]
pub struct Button {
    pin: PinGrant,
    pull: Pull,
    active: Active,
    open: bool,
}

impl Button {
    /// Inert. `config` unless the pin was claimed as an input.
    pub fn new(pin: PinGrant, active: Active) -> Result<Self, DeviceError> {
        let PinMode::Input(pull) = pin.mode() else {
            return Err(DeviceError::because(
                ErrorKind::Config,
                "a button needs a pin claimed as an input",
            ));
        };
        Ok(Self {
            pin,
            pull,
            active,
            open: false,
        })
    }

    fn located(&self, mut error: DeviceError, operation: &'static str) -> DeviceError {
        error.part = Some("button");
        error.pin = Some(self.pin.pin());
        error.operation = Some(operation);
        error
    }

    /// Ask the board to take the pin in this mode, so that a board that
    /// cannot says so now.
    pub fn open<L: BoardLink, C: Clock>(
        &mut self,
        session: &mut Session<L, C>,
    ) -> Result<(), DeviceError> {
        self.open = false;
        self.open_inner(session)
            .map_err(|error| self.located(error, "open"))?;
        self.open = true;
        Ok(())
    }

    fn open_inner<L: BoardLink, C: Clock>(
        &self,
        session: &mut Session<L, C>,
    ) -> Result<(), DeviceError> {
        let claim = PinProgram::GpioOpen(self.pull);
        let read = PinProgram::GpioRead(self.pull);
        session.fits(&self.pin, &[claim, read])?;
        session.now()?;
        match session.run_pin(&self.pin, claim, RunMode::Release)? {
            Value::Unit => Ok(()),
            _ => Err(DeviceError::new(ErrorKind::MalformedReading)),
        }
    }

    /// One look at the pin: the channel `pressed`, `0` or `1`.
    pub fn read<L: BoardLink, C: Clock>(
        &mut self,
        session: &mut Session<L, C>,
    ) -> Result<Reading, DeviceError> {
        self.read_inner(session)
            .map_err(|error| self.located(error, "read"))
    }

    fn read_inner<L: BoardLink, C: Clock>(
        &self,
        session: &mut Session<L, C>,
    ) -> Result<Reading, DeviceError> {
        session.usable()?;
        if !self.open {
            return Err(DeviceError::because(
                ErrorKind::Closed,
                "the button is not open",
            ));
        }
        let requested = session.now()?;
        let program = PinProgram::GpioRead(self.pull);
        let Value::Bool(high) = session.run_pin(&self.pin, program, RunMode::Release)? else {
            return Err(DeviceError::new(ErrorKind::MalformedReading));
        };
        let pressed = Channel {
            name: "pressed",
            unit: "bool",
            scale: 1,
            value: self.active.matches(high).into(),
        };
        let mut reading = Reading::new(&[pressed], &[high.into()]);
        reading.requested_ms = requested;
        reading.received_ms = session.now()?;
        Ok(reading)
    }

    /// Sends nothing: nothing of a button's is held on the board.
    pub fn close(&mut self) {
        self.open = false;
    }
}
