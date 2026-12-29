//! A lamp on a GPIO or PWM pin (BVM26, `led`): the first **actuator**.
//!
//! A sensor is asked and answers. An actuator is told, and then has to *stay*
//! told: the module that lit the lamp has halted, and the lamp must still be
//! lit. So an actuator's modules run with [`RunMode::Keep`], and everything
//! here follows from that one choice.
//!
//! ```text
//!   open()      drive the safe level, keep     (there is no unknown level)
//!   set(v)      release, drive v, keep         (every run is reset-flagged)
//!   close()     drive off, release             the pin ends undriven
//! ```
//!
//! **What it means to know a lamp is on.** The board says a `set` ran. After
//! that nothing watches the pin, so the only honest later answer is *unknown*,
//! with the time of the last news:
//!
//! | returned by | state |
//! | --- | --- |
//! | a successful `open` or `set` | `driven(value)` |
//! | [`Led::state`] later | `unknown` |
//! | after a run report of a fault, or a reset this library sent | `not_driven` |
//! | after a failed `close`, or a failed reset | `unknown` |
//!
//! **Only one at a time.** Today's boards do not hold an output across
//! another module (`held_resources` is not yet specified), so while a lamp is
//! open the session refuses every other transaction. **`close` it, or the
//! session stays reserved for it**: dropping a `Led` sends nothing, and
//! neither does the loss of the link, which leaves the pin driven. If the
//! object is gone, [`Session::release_all`] lets go of everything.
//!
//! **Every `set` is reset-flagged**, so the pin is undriven for the gap
//! between the release and the write. A kept output is therefore not enough
//! to carry a load that must never drop.

use crate::button::Active;
use crate::emit::PinProgram;
use crate::error::{DeviceError, ErrorKind, ResetOutcome};
use crate::plan::{PinGrant, PinMode};
use crate::session::{BoardLink, Clock, RunMode, Session, Value};
use board_vm_ir::features::Feature;

/// The full-scale PWM duty.
const MAX_DUTY: u32 = 65_535;

/// What would be harmed if the output stayed on. There is no default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Load {
    /// Nothing is harmed.
    Indicator,
    /// A motor, heater, valve, relay or lock.
    Power,
}

/// A lamp's options. None has a default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LedOptions {
    /// The level that lights it.
    pub active: Active,
    pub load: Load,
    /// Whether the level driven at `open` is "on". `true` needs an indicator.
    pub safe_on: bool,
    /// The brightness of "on", `1..=1000`: required on a PWM pin, refused on
    /// a GPIO one.
    pub brightness_permille: Option<u16>,
}

/// What is known about the pin. Every variant says when it was learned, on
/// the host's clock, and how long ago that was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActuatorState {
    Driven {
        value: bool,
        confirmed_ms: u64,
        age_ms: u64,
    },
    Unknown {
        confirmed_ms: u64,
        age_ms: u64,
    },
    NotDriven {
        confirmed_ms: u64,
        age_ms: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Closed,
    Open,
    /// A `close` failed: the pin may still be driven.
    FailedClose,
}

/// A lamp bound to the one output pin it was granted.
#[derive(Debug)]
pub struct Led {
    pin: PinGrant,
    options: LedOptions,
    phase: Phase,
    commanded: bool,
    confirmed_ms: u64,
    not_driven: bool,
    /// The session's count of releases when this lamp was opened.
    releases: u32,
}

fn config(detail: &'static str) -> DeviceError {
    DeviceError::because(ErrorKind::Config, detail)
}

fn closed() -> DeviceError {
    DeviceError::because(ErrorKind::Closed, "the lamp is not open")
}

impl Led {
    /// Inert. `config` if the options do not fit the pin or each other.
    pub fn new(pin: PinGrant, options: LedOptions) -> Result<Self, DeviceError> {
        match (pin.mode(), options.brightness_permille) {
            (PinMode::Output, None) => {}
            (PinMode::Pwm, Some(1..=1000)) => {}
            (PinMode::Output, Some(_)) => {
                return Err(config("a GPIO lamp has no brightness"));
            }
            (PinMode::Pwm, _) => {
                return Err(config("a PWM lamp needs a brightness of 1 to 1000"));
            }
            _ => return Err(config("a lamp needs an output or PWM pin")),
        }
        if options.safe_on && options.load == Load::Power {
            return Err(config("a power load cannot be safe when on"));
        }
        Ok(Self {
            pin,
            options,
            phase: Phase::Closed,
            commanded: false,
            confirmed_ms: 0,
            not_driven: false,
            releases: 0,
        })
    }

    /// `config` unless this session's plan issued the lamp's pin. Everything
    /// that reads or changes the session asks first: a lamp on board A must
    /// never give up, or report on, board B's hold of the same pin number.
    fn ours<L: BoardLink, C: Clock>(&self, session: &Session<L, C>) -> Result<(), DeviceError> {
        if session.plan().issued_pin(&self.pin) {
            Ok(())
        } else {
            Err(config("the handle belongs to another board"))
        }
    }

    /// The phase, after any [`Session::release_all`] since `open`: that let
    /// go of the pin without this lamp's knowing what it now is.
    fn phase_in<L: BoardLink, C: Clock>(&self, session: &Session<L, C>) -> Phase {
        match self.phase {
            Phase::Open if self.releases != session.releases() => Phase::FailedClose,
            phase => phase,
        }
    }

    /// The one module that puts the lamp on or off.
    ///
    /// | | GPIO, active high | PWM, active high | active low |
    /// | --- | --- | --- | --- |
    /// | on | high | `floor(permille x 65535 / 1000)` | low, `65535 - duty` |
    /// | off | low | `0` | high, `65535` |
    fn program(&self, on: bool) -> PinProgram {
        let Some(permille) = self.options.brightness_permille else {
            return PinProgram::GpioDrive(self.options.active.matches(true) == on);
        };
        let duty = if on {
            (u32::from(permille) * MAX_DUTY / 1000) as u16
        } else {
            0
        };
        PinProgram::PwmDrive(match self.options.active {
            Active::High => duty,
            Active::Low => u16::MAX - duty,
        })
    }

    fn located(&self, mut error: DeviceError, operation: &'static str) -> DeviceError {
        error.part = Some("led");
        error.pin = Some(self.pin.pin());
        error.operation = Some(operation);
        error
    }

    /// What this board must have before the pin is touched.
    fn admit<L: BoardLink, C: Clock>(&self, session: &Session<L, C>) -> Result<(), DeviceError> {
        session.fits(&self.pin, &[self.program(false), self.program(true)])?;
        let plan = session.plan();
        if self.options.load == Load::Power
            && !(plan.features().contains(Feature::LinkLossRelease)
                && plan.latch_before_direction())
        {
            return Err(config(
                "a power load needs a board that releases it when the link is lost",
            ));
        }
        if let Some(permille) = self.options.brightness_permille {
            let bits = u32::from(plan.pwm_bits().min(16));
            if bits == 0 {
                return Err(DeviceError::because(
                    ErrorKind::UnsupportedBoard,
                    "the board's table does not give its PWM resolution",
                ));
            }
            let duty = u32::from(permille) * MAX_DUTY / 1000;
            if duty >> (16 - bits) == 0 {
                return Err(config("that brightness is zero steps on this board"));
            }
        }
        Ok(())
    }

    /// What a failed run says about the pin. Returns whether a `RESET_VM`
    /// has been sent for it.
    ///
    /// Only two things show that the board let go: a run **report** saying
    /// the run faulted or spent its budget, and a `RESET_VM` that succeeded.
    /// An error **answer** shows nothing. The board refuses some runs before
    /// it touches anything (a program it does not hold, or will not admit),
    /// so a lamp lit by an earlier run stays lit.
    fn learn<L: BoardLink, C: Clock>(
        &mut self,
        session: &mut Session<L, C>,
        error: &mut DeviceError,
    ) -> bool {
        let (released, reset_sent) = match error.kind {
            // A report: no error code came with it.
            ErrorKind::BoardRefused if error.board_code.is_none() => (true, false),
            // An error answer, or an answer that cannot be believed: let go.
            ErrorKind::BoardRefused | ErrorKind::MalformedReading => {
                (session.abandon() == ResetOutcome::Ok, true)
            }
            // The session has already sent the reset.
            ErrorKind::BoardFault => (error.reset == Some(ResetOutcome::Ok), true),
            _ => (false, false),
        };
        // `confirmed_ms` is when the pin's state was last learned. A release
        // is news; `busy`, or an error answer whose reset failed, is not.
        if released {
            self.not_driven = true;
            self.confirmed_ms = session.now_or_last();
        }
        reset_sent
    }

    /// Run the module that drives `value` and keeps it.
    fn drive<L: BoardLink, C: Clock>(
        &mut self,
        session: &mut Session<L, C>,
        value: bool,
    ) -> Result<(), DeviceError> {
        let program = self.program(value);
        let result = match session.run_pin(&self.pin, program, RunMode::Keep) {
            Ok(Value::Unit) => Ok(()),
            Ok(_) => Err(DeviceError::new(ErrorKind::MalformedReading)),
            Err(error) => Err(error),
        };
        result.map_err(|mut error| {
            self.learn(session, &mut error);
            error
        })
    }

    fn driven(&mut self, value: bool, now: u64) -> ActuatorState {
        self.commanded = value;
        self.not_driven = false;
        self.confirmed_ms = now;
        ActuatorState::Driven {
            value,
            confirmed_ms: now,
            age_ms: 0,
        }
    }

    /// Check the board, then drive the safe level and keep it.
    pub fn open<L: BoardLink, C: Clock>(
        &mut self,
        session: &mut Session<L, C>,
    ) -> Result<ActuatorState, DeviceError> {
        self.open_inner(session)
            .map_err(|error| self.located(error, "open"))
    }

    fn open_inner<L: BoardLink, C: Clock>(
        &mut self,
        session: &mut Session<L, C>,
    ) -> Result<ActuatorState, DeviceError> {
        self.ours(session)?;
        session.usable()?;
        if self.phase_in(session) == Phase::Open {
            return Err(config("the lamp is already open"));
        }
        self.phase = Phase::Closed;
        self.admit(session)?;
        session.now()?;
        let safe = self.options.safe_on;
        self.drive(session, safe)?;
        match session.now() {
            Ok(now) => {
                self.phase = Phase::Open;
                self.releases = session.releases();
                session.hold(self.pin.pin());
                Ok(self.driven(safe, now))
            }
            // `open` fails, so nothing may stay lit behind it.
            Err(error) => {
                session.abandon();
                Err(error)
            }
        }
    }

    /// Light it or put it out.
    pub fn set<L: BoardLink, C: Clock>(
        &mut self,
        session: &mut Session<L, C>,
        value: bool,
    ) -> Result<ActuatorState, DeviceError> {
        self.set_inner(session, value)
            .map_err(|error| self.located(error, "set"))
    }

    fn set_inner<L: BoardLink, C: Clock>(
        &mut self,
        session: &mut Session<L, C>,
        value: bool,
    ) -> Result<ActuatorState, DeviceError> {
        self.ours(session)?;
        session.usable()?;
        if self.phase_in(session) != Phase::Open {
            return Err(closed());
        }
        session.now()?;
        self.drive(session, value)?;
        // The board has done it, whatever the clock says next.
        self.commanded = value;
        self.not_driven = false;
        let now = session.now()?;
        Ok(self.driven(value, now))
    }

    /// Drive "off", release the pin and give the session back.
    ///
    /// Closing a lamp that is not open does nothing. When the board cannot be
    /// told, the error says why, the lamp is closed all the same and its
    /// state is `unknown`: nobody claims the pin was released.
    pub fn close<L: BoardLink, C: Clock>(
        &mut self,
        session: &mut Session<L, C>,
    ) -> Result<(), DeviceError> {
        if self.phase != Phase::Open {
            return Ok(());
        }
        // Another board's session: change nothing, here or there. This comes
        // before the count of releases, which is the other session's too.
        self.ours(session)
            .map_err(|error| self.located(error, "close"))?;
        if self.phase_in(session) != Phase::Open {
            return Ok(());
        }
        let off = self.program(false);
        let mut result = match session.run_pin(&self.pin, off, RunMode::Release) {
            Ok(Value::Unit) => Ok(()),
            Ok(_) => Err(DeviceError::new(ErrorKind::MalformedReading)),
            Err(error) => Err(error),
        };
        if let Err(error) = &mut result {
            // The lamp is closed whatever happened, so it must not stay lit
            // if the board can still be told to let go.
            if !self.learn(session, error) && session.usable().is_ok() {
                session.abandon();
            }
        }
        session.unhold(self.pin.pin());
        self.phase = match result {
            Ok(()) => Phase::Closed,
            Err(_) => Phase::FailedClose,
        };
        result.map_err(|error| self.located(error, "close"))
    }

    /// What is known about the pin now. `closed` unless the lamp is open.
    pub fn state<L: BoardLink, C: Clock>(
        &self,
        session: &mut Session<L, C>,
    ) -> Result<ActuatorState, DeviceError> {
        self.ours(session)
            .map_err(|error| self.located(error, "state"))?;
        let not_driven = match self.phase_in(session) {
            Phase::FailedClose => false,
            // "Unsafe" wins over "closed": it is the message to read.
            Phase::Closed if session.is_unsafe() => {
                return Err(self.located(DeviceError::new(ErrorKind::BoardUnsafe), "state"));
            }
            Phase::Closed => return Err(self.located(closed(), "state")),
            Phase::Open if session.is_closed() => {
                return Err(self.located(closed(), "state"));
            }
            // After a failed reset nothing is claimed either way.
            Phase::Open => self.not_driven && !session.is_unsafe(),
        };
        let now = session
            .now()
            .map_err(|error| self.located(error, "state"))?;
        let confirmed_ms = self.confirmed_ms;
        let age_ms = now.saturating_sub(confirmed_ms);
        Ok(if not_driven {
            ActuatorState::NotDriven {
                confirmed_ms,
                age_ms,
            }
        } else {
            ActuatorState::Unknown {
                confirmed_ms,
                age_ms,
            }
        })
    }

    /// The last value the board accepted. Never evidence of the pin.
    pub fn last_commanded<L: BoardLink, C: Clock>(
        &self,
        session: &Session<L, C>,
    ) -> Result<bool, DeviceError> {
        self.ours(session)
            .map_err(|error| self.located(error, "last_commanded"))?;
        if self.phase_in(session) != Phase::Open || session.is_closed() {
            return Err(self.located(closed(), "last_commanded"));
        }
        Ok(self.commanded)
    }
}
