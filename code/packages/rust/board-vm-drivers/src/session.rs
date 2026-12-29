//! The executor: the only code in this crate that talks to a board.
//!
//! One [`Session`] stands for one board connection. It owns the resource plan,
//! so it can refuse a grant it did not issue, and it applies BVM26 section 5:
//! what to do after each kind of failure.
//!
//! | after | sends | then | if that reset fails |
//! | --- | --- | --- | --- |
//! | `board_refused` | `RESET_VM` before the next operation | open | `board_unsafe` |
//! | `board_fault` | `RESET_VM`, once | open | `board_unsafe` |
//! | `internal` | `RESET_VM`, once | closed | `board_unsafe` |
//! | `link`, `board_reset` | nothing | closed | |
//!
//! # What a module leaves behind, and what releases it
//!
//! Every run is **reset-flagged**: the board first releases whatever an
//! earlier run kept. What the new module claims then lasts as long as its
//! [`RunMode`] says. A sensor's or an input's module releases everything when
//! it halts. An actuator's keeps, so the pin stays driven after the module is
//! gone. A kept output is released by:
//!
//! | releases it | does not |
//! | --- | --- |
//! | the actuator's `close` | dropping the device or the session |
//! | any later upload (`PROGRAM_BEGIN`) or reset-flagged `RUN` | a new `HELLO` |
//! | `RESET_VM`, `STOP` | **the loss of the link, or the death of the host** |
//! | a fault, a spent budget, a board reset | |
//!
//! So a kept output survives a pulled cable, and nothing in V1 releases it
//! there: that is why a `power` load is refused (BVM26, "Link loss leaves
//! outputs held"). And because any other module would release it, **while an
//! actuator is open the executor runs nothing but that actuator's modules**.
//!
//! The link and the clock are injected. This module opens no port and reads
//! no time of its own.

use crate::driver::{Driver, Reading, Request, Step, TxResult};
use crate::emit::{self, Module, PinProgram, Target, UploadCap};
use crate::error::{classify_board_code, AnswerTo, DeviceError, ErrorKind, ResetOutcome};
use crate::plan::{I2cDevice, PinGrant, ResourcePlan};
use crate::transaction::{BusTransaction, Bytes, ResultSpec};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// The longest a link timeout may be raised to.
pub const MAX_LINK_TIMEOUT_MS: u32 = 60_000;
/// The largest host time every language holds exactly: 2^53 - 1.
const MAX_TIME_MS: i64 = (1 << 53) - 1;
/// The most transactions one `open` or `read` may take. Every driver here
/// needs four at most; a driver that keeps asking is a defect.
const MAX_TRANSACTIONS: usize = 16;

/// The host clock and sleeper, as one object so that a fake's sleep advances
/// the time it reports.
pub trait Clock {
    /// Milliseconds, never negative, never going backwards, at most 2^53 - 1.
    fn now_ms(&mut self) -> i64;
    fn sleep_ms(&mut self, ms: u32);
}

/// Why a request to the board failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkFailure {
    /// The board answered with a BVM01 error code.
    Board { code: u16, offset: Option<u32> },
    /// Nothing usable came back: a timeout, a closed port, a bad frame.
    Transport,
}

/// The status of a run report (BVM01).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Halted,
    Running,
    Stopped,
    BudgetExceeded,
    Faulted,
}

/// The value a run returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Unit,
    U8(u8),
    Bytes(Bytes),
    Bool(bool),
    U16(u16),
    /// Any other type: no module of this crate returns one.
    Other,
}

/// What the board does with a module's claims when it halts. Both run with
/// the reset flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunMode {
    /// Release every handle and output.
    Release,
    /// `keep_handles_after_run`: leave them as the module left them.
    Keep,
}

/// A run report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunReply {
    pub status: RunStatus,
    pub value: Value,
}

/// The three things the executor asks of a board connection.
pub trait BoardLink {
    /// `PROGRAM_BEGIN`, chunks, `PROGRAM_END`.
    fn upload(&mut self, module: &[u8]) -> Result<(), LinkFailure>;
    /// `RUN` the uploaded module in the foreground, **with the reset flag**,
    /// and with `keep_handles_after_run` exactly when `mode` is
    /// [`RunMode::Keep`].
    fn run(&mut self, instruction_budget: u32, mode: RunMode) -> Result<RunReply, LinkFailure>;
    /// `RESET_VM`.
    fn reset_vm(&mut self) -> Result<(), LinkFailure>;
    /// How long the link waits for a reply.
    fn timeout_ms(&self) -> u32;
    /// Fails if the transport cannot wait that long.
    fn set_timeout_ms(&mut self, ms: u32) -> Result<(), LinkFailure>;
}

/// Restores the link timeout on every way out, a panic included.
struct Raised<'a, L: BoardLink> {
    link: &'a mut L,
    previous: Option<u32>,
}

impl<L: BoardLink> Raised<'_, L> {
    fn restore(&mut self) -> Result<(), LinkFailure> {
        match self.previous.take() {
            Some(ms) => self.link.set_timeout_ms(ms),
            None => Ok(()),
        }
    }
}

impl<L: BoardLink> Drop for Raised<'_, L> {
    fn drop(&mut self) {
        // Only reached on an unwind: there is nobody left to tell.
        let _ = self.restore();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Ready,
    /// The last run was refused: reset before anything else.
    NeedsReset,
    Closed,
    /// A reset failed: only a power cycle helps.
    Unsafe,
}

/// What one transaction returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    None,
    Bytes(Bytes),
    /// The poll at this step index gave up.
    GaveUp(u8),
}

/// One board connection.
pub struct Session<L: BoardLink, C: Clock> {
    link: L,
    clock: C,
    plan: ResourcePlan,
    cap: UploadCap,
    /// The module the board's program slot holds, so that an identical one is
    /// re-run without another upload. Forgotten after any error.
    loaded: Option<Vec<u8>>,
    state: State,
    /// The pin of the open actuator, whose output any other module would
    /// release.
    actuator: Option<u8>,
    /// How many times [`Session::release_all`] has been asked for. An
    /// actuator opened before the latest one is no longer open.
    releases: u32,
    last_ms: i64,
}

impl<L: BoardLink, C: Clock> Session<L, C> {
    pub fn new(link: L, clock: C, plan: ResourcePlan, cap: UploadCap) -> Self {
        Self {
            link,
            clock,
            plan,
            cap,
            loaded: None,
            state: State::Ready,
            actuator: None,
            releases: 0,
            last_ms: 0,
        }
    }

    /// Claim handles here.
    pub fn plan_mut(&mut self) -> &mut ResourcePlan {
        &mut self.plan
    }

    /// Look at the link.
    pub fn link(&self) -> &L {
        &self.link
    }

    /// Use the link directly. The caller may upload a module of its own, so
    /// what the board's program slot holds is forgotten: a later transaction
    /// is always uploaded again and can never run the caller's module.
    pub fn link_mut(&mut self) -> &mut L {
        self.loaded = None;
        &mut self.link
    }

    /// Call after anything else changes the board's program slot.
    pub fn forget_program(&mut self) {
        self.loaded = None;
    }

    pub(crate) fn plan(&self) -> &ResourcePlan {
        &self.plan
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.state == State::Closed
    }

    pub(crate) fn is_unsafe(&self) -> bool {
        self.state == State::Unsafe
    }

    /// Record that the actuator on `pin` holds the session.
    pub(crate) fn hold(&mut self, pin: u8) {
        self.actuator = Some(pin);
    }

    /// Give up the hold, if the actuator on `pin` is the one that has it.
    pub(crate) fn unhold(&mut self, pin: u8) {
        if self.actuator == Some(pin) {
            self.actuator = None;
        }
    }

    pub(crate) fn releases(&self) -> u32 {
        self.releases
    }

    /// Release everything the board holds for this session: `RESET_VM`, then
    /// no actuator holds the session and every one opened before now is no
    /// longer open, its state `unknown`.
    ///
    /// This is the way out when the lamp object itself is gone (collected by
    /// a language binding, dropped by a failure policy) or cannot be closed,
    /// and what the end of a program should call. `closed` if the session has
    /// ended, when nothing can be sent; `board_unsafe` if the reset fails.
    pub fn release_all(&mut self) -> Result<(), DeviceError> {
        let located = |mut error: DeviceError| {
            error.operation = Some("release_all");
            error
        };
        self.usable().map_err(located)?;
        self.releases = self.releases.wrapping_add(1);
        if self.abandon() == ResetOutcome::Failed {
            return Err(located(DeviceError::new(ErrorKind::BoardUnsafe)));
        }
        self.actuator = None;
        Ok(())
    }

    /// The last time the clock gave that could be believed, after asking
    /// again: for stamping what has already happened.
    pub(crate) fn now_or_last(&mut self) -> u64 {
        self.now().unwrap_or(self.last_ms as u64)
    }

    /// `RESET_VM` now, to let go of anything a module may have left held.
    pub(crate) fn abandon(&mut self) -> ResetOutcome {
        self.loaded = None;
        let outcome = self.reset();
        if outcome == ResetOutcome::Ok && self.state == State::NeedsReset {
            self.state = State::Ready;
        }
        outcome
    }

    pub(crate) fn now(&mut self) -> Result<u64, DeviceError> {
        let now = self.clock.now_ms();
        if now < self.last_ms || now > MAX_TIME_MS {
            return Err(DeviceError::because(
                ErrorKind::Config,
                "the clock went backwards or out of range",
            ));
        }
        self.last_ms = now;
        Ok(now as u64)
    }

    /// Refuse an operation on a session that can no longer be used.
    pub(crate) fn usable(&self) -> Result<(), DeviceError> {
        match self.state {
            State::Unsafe => Err(DeviceError::new(ErrorKind::BoardUnsafe)),
            State::Closed => Err(DeviceError::new(ErrorKind::Closed)),
            State::Ready | State::NeedsReset => Ok(()),
        }
    }

    fn reset(&mut self) -> ResetOutcome {
        match self.link.reset_vm() {
            Ok(()) => ResetOutcome::Ok,
            Err(_) => {
                self.state = State::Unsafe;
                ResetOutcome::Failed
            }
        }
    }

    /// Apply "what follows" to an error the board or link produced.
    fn after(&mut self, mut error: DeviceError) -> DeviceError {
        self.loaded = None;
        match error.kind {
            ErrorKind::BoardRefused => self.state = State::NeedsReset,
            ErrorKind::BoardFault => error.reset = Some(self.reset()),
            ErrorKind::Internal => {
                let outcome = self.reset();
                error.reset = Some(outcome);
                if outcome == ResetOutcome::Ok {
                    self.state = State::Closed;
                }
            }
            ErrorKind::Link | ErrorKind::BoardReset => self.state = State::Closed,
            _ => {}
        }
        error
    }

    /// Run a module with the link timeout raised over its worst case.
    fn timed(&mut self, module: &Module, mode: RunMode) -> Result<RunReply, DeviceError> {
        let previous = self.link.timeout_ms();
        if module.worst_case_ms <= previous {
            return exchange(&mut self.link, &mut self.loaded, module, mode);
        }
        if module.worst_case_ms > MAX_LINK_TIMEOUT_MS {
            return Err(DeviceError::because(
                ErrorKind::Config,
                "the transaction can outlast the longest link timeout",
            ));
        }
        if self.link.set_timeout_ms(module.worst_case_ms).is_err() {
            return Err(DeviceError::because(
                ErrorKind::Config,
                "the link cannot wait long enough for this transaction",
            ));
        }
        let mut raised = Raised {
            link: &mut self.link,
            previous: Some(previous),
        };
        let reply = exchange(raised.link, &mut self.loaded, module, mode);
        match (raised.restore(), reply) {
            (Ok(()), reply) => reply,
            (Err(_), Ok(_)) => Err(DeviceError::new(ErrorKind::Link)),
            (Err(_), Err(error)) => Err(error),
        }
    }

    /// Run one transaction against one granted part.
    ///
    /// This is BVM26's `device.transact(steps, result)`; the built-in drivers
    /// go through it too.
    pub fn execute(
        &mut self,
        device: &I2cDevice,
        transaction: &BusTransaction,
    ) -> Result<Outcome, DeviceError> {
        let (bus, address) = (device.bus(), device.address());
        self.execute_inner(device, transaction)
            .map_err(|mut error| {
                error.bus = Some(bus);
                error.address = Some(address);
                error
            })
    }

    fn execute_inner(
        &mut self,
        device: &I2cDevice,
        transaction: &BusTransaction,
    ) -> Result<Outcome, DeviceError> {
        self.usable()?;
        if !self.plan.issued(device) {
            return Err(DeviceError::because(
                ErrorKind::Config,
                "the handle belongs to another board",
            ));
        }
        let module = emit::module(transaction, device.bus(), device.address(), self.cap)?;
        let value = self.run_module(&module, RunMode::Release, None)?;
        Self::decode(transaction, value).map_err(|error| self.after(error))
    }

    /// Run one compiled module and return what it returned. `holder` is the
    /// actuator's pin when the module is that actuator's own.
    fn run_module(
        &mut self,
        module: &Module,
        mode: RunMode,
        holder: Option<u8>,
    ) -> Result<Value, DeviceError> {
        // Before anything at all, a reset included: that would release it.
        if self.actuator.is_some() && self.actuator != holder {
            return Err(DeviceError::because(
                ErrorKind::UnsupportedBoard,
                "outputs are not held: close the actuator first",
            ));
        }
        if self.state == State::NeedsReset {
            if self.reset() == ResetOutcome::Failed {
                return Err(DeviceError::new(ErrorKind::BoardUnsafe));
            }
            self.state = State::Ready;
        }
        let reply = self
            .timed(module, mode)
            .map_err(|error| self.after(error))?;
        match reply.status {
            RunStatus::Halted => Ok(reply.value),
            RunStatus::Running | RunStatus::Stopped => Err(self.after(DeviceError::because(
                ErrorKind::Internal,
                "a foreground run did not finish",
            ))),
            RunStatus::BudgetExceeded | RunStatus::Faulted => {
                Err(self.after(DeviceError::new(ErrorKind::BoardRefused)))
            }
        }
    }

    /// Run one pin program on a granted pin.
    pub(crate) fn run_pin(
        &mut self,
        grant: &PinGrant,
        program: PinProgram,
        mode: RunMode,
    ) -> Result<Value, DeviceError> {
        self.usable()?;
        if !self.plan.issued_pin(grant) {
            return Err(DeviceError::because(
                ErrorKind::Config,
                "the handle belongs to another board",
            ));
        }
        let module = emit::pin_module(program, grant.pin(), self.cap)?;
        let holder =
            (mode == RunMode::Keep || self.actuator == Some(grant.pin())).then(|| grant.pin());
        self.run_module(&module, mode, holder)
    }

    /// The checks every `open` of a pin device starts with: the session can
    /// be used and every module the device will ever send fits. (A board
    /// without the feature refused the claim, so there is no handle to open.)
    pub(crate) fn fits(
        &self,
        grant: &PinGrant,
        programs: &[PinProgram],
    ) -> Result<(), DeviceError> {
        self.usable()?;
        for &program in programs {
            if emit::pin_module(program, grant.pin(), self.cap).is_err() {
                return Err(DeviceError::because(
                    ErrorKind::UnsupportedBoard,
                    "the board's upload cap is too small for this device",
                ));
            }
        }
        Ok(())
    }

    fn decode(transaction: &BusTransaction, value: Value) -> Result<Outcome, DeviceError> {
        let gave_up = |index: u8| {
            matches!(
                transaction.steps().nth(index.into()),
                Some(crate::transaction::BusStep::Poll { .. })
            )
        };
        match (transaction.result(), value) {
            (_, Value::U8(index)) if gave_up(index) => Ok(Outcome::GaveUp(index)),
            (ResultSpec::None, Value::Unit) => Ok(Outcome::None),
            (ResultSpec::Read { n, .. }, Value::Bytes(bytes))
                if bytes.as_slice().len() == usize::from(*n) =>
            {
                Ok(Outcome::Bytes(bytes))
            }
            (_, value) => {
                let mut error = DeviceError::new(ErrorKind::MalformedReading);
                if let Value::Bytes(bytes) = value {
                    error.raw = Some(bytes.as_slice().to_vec());
                }
                Err(error)
            }
        }
    }

    /// Run a user's own transaction. A poll that gives up is `not_ready`;
    /// otherwise the result is empty or exactly the bytes asked for.
    pub fn transact(
        &mut self,
        device: &I2cDevice,
        transaction: &BusTransaction,
    ) -> Result<Vec<u8>, DeviceError> {
        let operation = |mut error: DeviceError| {
            error.operation = Some("transact");
            error
        };
        match self.execute(device, transaction).map_err(operation)? {
            Outcome::None => Ok(Vec::new()),
            Outcome::Bytes(bytes) => Ok(bytes.as_slice().to_vec()),
            Outcome::GaveUp(_) => {
                let mut error = DeviceError::new(ErrorKind::NotReady);
                error.bus = Some(device.bus());
                error.address = Some(device.address());
                Err(operation(error))
            }
        }
    }
}

/// The error a failed request is, with where the board said it was.
fn failed(failure: LinkFailure, answer: AnswerTo, module: &Module) -> DeviceError {
    match failure {
        LinkFailure::Transport => DeviceError::new(ErrorKind::Link),
        LinkFailure::Board { code, offset } => {
            let mut error = DeviceError::new(classify_board_code(code, answer));
            error.board_code = Some(code);
            if answer == AnswerTo::Run {
                error.offset = offset;
                error.step = offset
                    .and_then(|at| module.action_at(at))
                    .map(|action| describe(action, module.target));
            }
            error
        }
    }
}

/// Upload the module, unless the board already holds exactly it, and run it.
fn exchange<L: BoardLink>(
    link: &mut L,
    loaded: &mut Option<Vec<u8>>,
    module: &Module,
    mode: RunMode,
) -> Result<RunReply, DeviceError> {
    if loaded.as_deref() != Some(module.bytes.as_slice()) {
        *loaded = None;
        link.upload(&module.bytes)
            .map_err(|failure| failed(failure, AnswerTo::Upload, module))?;
        *loaded = Some(module.bytes.clone());
    }
    link.run(module.instruction_budget, mode)
        .map_err(|failure| failed(failure, AnswerTo::Run, module))
}

/// "reading register 0xD0 at 0x76 on bus 1", or "writing pin 13".
fn describe(action: emit::Action, target: Target) -> String {
    use emit::Action;
    let (bus, address) = match target {
        Target::I2c { bus, address } => (bus, address),
        Target::Pin(pin) => {
            let what = match action {
                Action::OpenPin => "opening",
                Action::ReadPin => "reading",
                Action::SamplePin => "sampling",
                _ => "writing",
            };
            return format!("{what} pin {pin}");
        }
    };
    let what = match action {
        Action::OpenBus => return format!("opening bus {bus}"),
        Action::Write(register) => format!("writing register {register:#04X}"),
        Action::Sleep => String::from("sleeping"),
        Action::Poll(register) => format!("polling register {register:#04X}"),
        Action::Read(Some(register)) => format!("reading register {register:#04X}"),
        // A pin action is never in an I2C module.
        Action::Read(None)
        | Action::OpenPin
        | Action::ReadPin
        | Action::WritePin
        | Action::SamplePin => String::from("reading"),
    };
    format!("{what} at {address:#04X} on bus {bus}")
}

/// A driver bound to the one part it was granted.
///
/// The sensor owns its grant, so the address stays claimed for the life of the
/// session: [`Sensor::close`] and a later [`Sensor::open`] use the same one.
#[derive(Debug)]
pub struct Sensor<D: Driver> {
    driver: D,
    device: I2cDevice,
    open: bool,
}

impl<D: Driver> Sensor<D> {
    /// Inert: nothing is sent until [`Self::open`].
    pub fn new(driver: D, device: I2cDevice) -> Self {
        Self {
            driver,
            device,
            open: false,
        }
    }

    pub fn driver(&self) -> &D {
        &self.driver
    }

    /// Where an error happened.
    fn located(&self, mut error: DeviceError, operation: &'static str) -> DeviceError {
        error.part = Some(self.driver.part());
        error.operation = Some(operation);
        error.bus = Some(self.device.bus());
        error.address = Some(self.device.address());
        error
    }

    fn drive<L: BoardLink, C: Clock>(
        &mut self,
        session: &mut Session<L, C>,
        request: Request,
    ) -> Result<Option<Reading>, DeviceError> {
        let mut step = self.driver.begin(request);
        for _ in 0..MAX_TRANSACTIONS {
            match step {
                Step::Opened => return Ok(None),
                Step::Done(reading) => return Ok(Some(reading)),
                Step::Fail(fault) => {
                    let mut error = DeviceError::because(fault.kind, fault.detail);
                    error.raw = fault.raw.map(|raw| raw.as_slice().to_vec());
                    return Err(error);
                }
                Step::Run(transaction) => {
                    let outcome = session.execute(&self.device, &transaction)?;
                    step = self.driver.resume(match &outcome {
                        Outcome::None => TxResult::None,
                        Outcome::Bytes(bytes) => TxResult::Bytes(bytes.as_slice()),
                        Outcome::GaveUp(index) => TxResult::GaveUp(*index),
                    });
                }
            }
        }
        Err(session.after(DeviceError::because(
            ErrorKind::Internal,
            "the driver asked for too many transactions",
        )))
    }

    /// Check the board, read the chip id and set the part up.
    pub fn open<L: BoardLink, C: Clock>(
        &mut self,
        session: &mut Session<L, C>,
    ) -> Result<(), DeviceError> {
        self.open = false;
        let needs = self.driver.requirements();
        let unsupported = |why| Err(DeviceError::because(ErrorKind::UnsupportedBoard, why));
        let result = session.usable().and_then(|()| {
            if needs.features.difference(session.plan.features()).bits() != 0 {
                unsupported("the board lacks a feature this driver needs")
            } else if usize::from(needs.max_module_bytes) > session.cap.bytes() {
                unsupported("the board's upload cap is too small for this driver")
            } else {
                session
                    .now()
                    .and_then(|_| self.drive(session, Request::Open))
            }
        });
        result.map_err(|error| self.located(error, "open"))?;
        self.open = true;
        Ok(())
    }

    /// One reading, stamped with the host's clock.
    pub fn read<L: BoardLink, C: Clock>(
        &mut self,
        session: &mut Session<L, C>,
    ) -> Result<Reading, DeviceError> {
        let result = self.read_inner(session);
        result.map_err(|error| self.located(error, "read"))
    }

    fn read_inner<L: BoardLink, C: Clock>(
        &mut self,
        session: &mut Session<L, C>,
    ) -> Result<Reading, DeviceError> {
        session.usable()?;
        if !self.open {
            return Err(DeviceError::because(
                ErrorKind::Closed,
                "the sensor is not open",
            ));
        }
        let requested = session.now()?;
        let Some(mut reading) = self.drive(session, Request::Read)? else {
            return Err(session.after(DeviceError::because(
                ErrorKind::Internal,
                "the driver finished a read without a reading",
            )));
        };
        reading.requested_ms = requested;
        reading.received_ms = session.now()?;
        Ok(reading)
    }

    /// Sends nothing: nothing of a sensor's is held on the board between
    /// transactions.
    pub fn close(&mut self) {
        self.open = false;
    }
}
