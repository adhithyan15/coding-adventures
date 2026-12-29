//! A voltage on an ADC pin (BVM26, `analog`): a divider, a potentiometer, a
//! light sensor.
//!
//! An analog-to-digital converter is a ruler for voltage. The board scales
//! whatever its ruler has to 16 bits, so the code is a fraction of the
//! reference voltage:
//!
//! ```text
//!   code 0      -> 0 V
//!   code 32768  -> half the reference
//!   code 65535  -> the reference
//!
//!   voltage_mv = floor(code x reference_mv / 65535)
//! ```
//!
//! The code alone says nothing in volts. The reference comes from the
//! `reference_mv` option or from the board's table, and if neither gives it
//! the pin is not opened: a guessed reference would be a wrong voltage that
//! looks right.
//!
//! Nothing stays claimed on the board between calls: the port returns the pin
//! to its safe state after each sample, so `close` sends nothing.

use crate::driver::{Channel, Reading};
use crate::emit::PinProgram;
use crate::error::{DeviceError, ErrorKind};
use crate::plan::{PinGrant, PinMode};
use crate::session::{BoardLink, Clock, RunMode, Session, Value};

/// The largest reference voltage accepted, in millivolts.
pub const MAX_REFERENCE_MV: u16 = 5500;

fn config(detail: &'static str) -> DeviceError {
    DeviceError::because(ErrorKind::Config, detail)
}

fn in_range(reference_mv: u16) -> Result<u16, DeviceError> {
    if (1..=MAX_REFERENCE_MV).contains(&reference_mv) {
        Ok(reference_mv)
    } else {
        Err(config("a reference voltage is 1 to 5500 mV"))
    }
}

/// An analog input bound to the one pin it was granted.
#[derive(Debug)]
pub struct Analog {
    pin: PinGrant,
    /// What the caller said, if anything.
    option_mv: Option<u16>,
    /// The reference in use; `Some` exactly while open.
    open_mv: Option<u16>,
}

impl Analog {
    /// Inert. `config` unless the pin was claimed as analog and any
    /// `reference_mv` given is in range.
    pub fn new(pin: PinGrant, reference_mv: Option<u16>) -> Result<Self, DeviceError> {
        if pin.mode() != PinMode::Analog {
            return Err(config("an analog input needs a pin claimed as analog"));
        }
        Ok(Self {
            pin,
            option_mv: reference_mv.map(in_range).transpose()?,
            open_mv: None,
        })
    }

    /// The reference in use, while open.
    pub fn reference_mv(&self) -> Option<u16> {
        self.open_mv
    }

    fn located(&self, mut error: DeviceError, operation: &'static str) -> DeviceError {
        error.part = Some("analog");
        error.pin = Some(self.pin.pin());
        error.operation = Some(operation);
        error
    }

    fn sample<L: BoardLink, C: Clock>(
        &self,
        session: &mut Session<L, C>,
    ) -> Result<u16, DeviceError> {
        match session.run_pin(&self.pin, PinProgram::AdcRead, RunMode::Release)? {
            Value::U16(code) => Ok(code),
            _ => Err(DeviceError::new(ErrorKind::MalformedReading)),
        }
    }

    /// Settle the reference and take one sample, so that a board that cannot
    /// read this pin says so now.
    pub fn open<L: BoardLink, C: Clock>(
        &mut self,
        session: &mut Session<L, C>,
    ) -> Result<(), DeviceError> {
        self.open_mv = None;
        let reference = self
            .open_inner(session)
            .map_err(|error| self.located(error, "open"))?;
        self.open_mv = Some(reference);
        Ok(())
    }

    fn open_inner<L: BoardLink, C: Clock>(
        &self,
        session: &mut Session<L, C>,
    ) -> Result<u16, DeviceError> {
        session.fits(&self.pin, &[PinProgram::AdcRead])?;
        let reference = match self.option_mv.or(session.plan().adc_reference_mv()) {
            Some(mv) => in_range(mv)?,
            None => return Err(config("give reference_mv: the board's table has none")),
        };
        session.now()?;
        self.sample(session)?;
        Ok(reference)
    }

    /// One sample: the channels `sample` (0 to 65535) and `voltage` (mV).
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
        let Some(reference) = self.open_mv else {
            return Err(DeviceError::because(
                ErrorKind::Closed,
                "the analog input is not open",
            ));
        };
        let requested = session.now()?;
        let code = self.sample(session)?;
        // At most 65,535 x 5,500, which fits 32 unsigned bits.
        let millivolts = u32::from(code) * u32::from(reference) / u32::from(u16::MAX);
        let channels = [
            Channel {
                name: "sample",
                unit: "raw",
                scale: 1,
                value: code.into(),
            },
            Channel {
                name: "voltage",
                unit: "mV",
                scale: 1,
                value: millivolts as i32,
            },
        ];
        let mut reading = Reading::new(&channels, &code.to_be_bytes());
        reading.requested_ms = requested;
        reading.received_ms = session.now()?;
        Ok(reading)
    }

    /// Sends nothing: nothing of an input's is held on the board.
    pub fn close(&mut self) {
        self.open_mv = None;
    }
}
