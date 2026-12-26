//! The session as a machine that does no I/O of its own (spec PRN32
//! section 6).
//!
//! It never blocks, reads a clock or touches a link. It asks for one thing at
//! a time:
//!
//! ```text
//!   Command ──► machine ──► PortRequest{Write | Read}   ──► host performs it
//!                  ▲    └─► wake_at(t)                  ──► host sets a timer
//!                  └───────── PortInput{Done | Timer}   ◄──
//!                  machine ──► Event{Connected | Started | Stepped | Status}
//! ```
//!
//! One operation is in progress at a time:
//!
//! ```text
//!   Start / Status:  drain ──► query ──► (start: checks and dry run)
//!   Step, sending:   [last look] / read a report ──► write one chunk
//!   Step, awaiting:  read a report ──► (nothing? pause)
//! ```
//!
//! ## The busy printer
//!
//! A QL printer must not be sent *any* command while it prints. The machine
//! therefore remembers "we heard it printing and have not heard it stop", and
//! while that holds, `Start` and `Status` only listen:
//!
//! | heard while draining  | remembered before | then                 |
//! |-----------------------|-------------------|----------------------|
//! | nothing               | no                | ask                  |
//! | nothing               | yes               | refuse, write nothing |
//! | printing              | either            | refuse, write nothing |
//! | receiving, or error   | either            | ask                  |
//!
//! ## A lapsed effect is never tried again
//!
//! The driver reports an effect whose deadline passed, or whose result was
//! lost, as [`Input::Lapsed`]. Nothing is ever asked for again because of it:
//!
//! | what lapsed                          | while a job runs | otherwise      |
//! |--------------------------------------|------------------|----------------|
//! | a write or read, not made or in doubt | `InDoubt`, latched | the command fails |
//! | abandoned, cancelled, command lost   | `InDoubt`, latched | latched        |
//! | a read back at its deadline, empty   | nothing: a waiting link does that       |

// Outcomes carry the printer's status inline, so they are large and rare.
#![allow(clippy::large_enum_variant, clippy::result_large_err)]

use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use command_stream::validate::{JobValidator, ValidationError};
use device_link::{Direction, LinkError, LinkProperties, Progress, WriteError};
use effect_machine::{EffectId, Lapsed, Machine, Outbox};
use host_ports::effect::{PortCall, PortInput, PortRequest, PortResult};
use mono_clock::{Ticks, Wait};
use print_media::{Media, MediaLength, MediaRequest, ResolvedMedia};
use print_raster::RasterSpec;
use printer_dialect::{
    Boundary, Emit, EncodeError, Expectations, JobEncoder, JobHeader, JobPhase, ModelMatch, Report,
    StreamDialect, ValidatorFactory, Verdict, MIN_CHUNK,
};
use printer_model::{
    CancelOutcome, Completion, DeviceError, DeviceIdentity, DeviceJob, DeviceSignal, DeviceState,
    DialectRejection, Doubt, Failure, FailureKind, JobOutcome, JobTag, JobTicket, PageData,
    PrinterCapabilities, PrinterStatus, Step,
};

use crate::run::{Phase, Run};
use crate::{JobDetail, SessionConfig};

/// Reads are this size: a multiple of every USB bulk packet size, because a
/// shorter buffer lost replies on hardware (seen with the earlier prototype this
/// crate's rules come from, PRN32 section 11.1; this crate has driven none).
const READ_BYTES: usize = 512;
/// The least time a read is given, so that a tiny or zero `poll_pause` does
/// not make every read lapse before it is made.
const MIN_READ_WINDOW: Duration = Duration::from_millis(10);
/// Reply bytes kept while waiting for a whole frame.
const INBOX_LIMIT: usize = 4096;
/// Events kept until drained; older ones give way.
const SIGNAL_LIMIT: usize = 256;
/// Chunks in one job, so that a broken encoder cannot loop.
const MAX_CHUNKS: u32 = 1 << 20;
const MAX_PAGES: u32 = 10_000;
/// Leftover replies looked at just before the first job byte.
const LAST_LOOK: u32 = 16;
/// Rounds of one status query, for dialects that ask several things.
const QUERY_ROUNDS: u8 = 8;

/// What a host asks of the session.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Command {
    /// Send the dialect's connect bytes on a newly opened link.
    Connect,
    /// A status query.
    Status,
    /// Preflight a job. Sends no job byte.
    Start { ticket: JobTicket, limit: Wait },
    /// Do the next piece of a started job: at most one chunk, or one look for
    /// a report.
    Step,
    /// `Start`, then step by itself until the job ends. For hosts that have
    /// no loop of their own.
    Print { ticket: JobTicket, limit: Wait },
}

/// Everything that can reach the machine.
#[derive(Clone, PartialEq, Debug)]
pub enum Input {
    Command(Command),
    /// The result of an effect, or a timer.
    Port(PortInput),
    /// An effect that did not end in time, or was lost.
    Lapsed(Lapse),
}

/// [`effect_machine::Lapsed`], with a late result unwrapped.
#[derive(Clone, PartialEq, Debug)]
pub enum Lapse {
    /// Its deadline passed before it was performed.
    NotStarted(EffectId),
    /// It was performed; the result came too late, or not at all.
    InDoubt {
        id: EffectId,
        late: Option<PortResult>,
    },
    /// The step that asked for it did not return.
    Abandoned(EffectId),
    /// It was cancelled before it was performed.
    Cancelled(EffectId),
    /// The step handling a command did not return.
    CommandLost,
}

/// What the machine hears of a lapsed effect.
pub(crate) fn lapse_input(lapsed: Lapsed<Input>) -> Input {
    Input::Lapsed(match lapsed {
        Lapsed::NotStarted { id } => Lapse::NotStarted(id),
        Lapsed::InDoubt { id, late } => Lapse::InDoubt {
            id,
            late: match late.map(|input| *input) {
                Some(Input::Port(PortInput::Done(_, result))) => Some(result),
                _ => None,
            },
        },
        Lapsed::Abandoned { id } => Lapse::Abandoned(id),
        Lapsed::Cancelled { id } => Lapse::Cancelled(id),
        Lapsed::CommandLost => Lapse::CommandLost,
    })
}

impl From<PortInput> for Input {
    fn from(input: PortInput) -> Self {
        Input::Port(input)
    }
}

/// The answer to a command.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Event {
    Connected(Result<(), DeviceError>),
    Started(Result<(), Failure>),
    Stepped(Step),
    Status(Result<PrinterStatus, DeviceError>),
}

type Out = Outbox<PortRequest, Event>;

/// Why the printer is being asked.
enum Why {
    Status,
    Start { ticket: JobTicket, limit: Ticks },
}

/// Listening to what is left over, before asking anything.
#[derive(Clone, Copy)]
struct Drain {
    began: Ticks,
    heard: Ticks,
    reads: u32,
}

/// One status query.
#[derive(Clone, Copy)]
struct Query {
    attempt: u8,
    round: u8,
    deadline: Ticks,
    polls: u32,
}

/// What a step is waiting for.
#[derive(Clone, Copy)]
enum At {
    /// A report that may be waiting, between two chunks.
    Sending,
    /// Replies already there before the first byte.
    LastLook { count: u32 },
    /// The chunk to be accepted.
    Writing { len: usize, boundary: Boundary },
    /// Why a write failed, if the printer will say.
    Hearing {
        error: LinkError,
        progress: Progress,
    },
    /// The report of the page that is out.
    Awaiting,
    /// An error an unreporting job may already have caused.
    FinalLook,
}

#[derive(Clone, Copy)]
enum Op {
    Idle,
    Connect,
    Drain(Drain),
    Query(Query),
    Step(At),
}

/// The one thing the machine is waiting for.
enum Pending {
    None,
    Effect {
        id: EffectId,
        write: bool,
    },
    Pause {
        since: Ticks,
        until: Ticks,
    },
    /// A self-driven job waiting for its next turn.
    Turn,
}

/// What came of looking for a report.
enum Heard {
    Report(Report),
    Nothing,
    /// Bytes that are no frame.
    Garbage,
    Link(LinkError),
}

fn encode_failure(error: EncodeError) -> FailureKind {
    match error {
        EncodeError::Source(_) | EncodeError::SpecChanged => FailureKind::JobSource,
        EncodeError::BufferTooSmall => invalid("buffer"),
    }
}

fn invalid(rule: &'static str) -> FailureKind {
    FailureKind::Rejected(DialectRejection::InvalidEncoding { rule })
}

fn gate_failure(error: ValidationError) -> FailureKind {
    invalid(error.rule.0)
}

/// The session's state and rules, without its job or its link.
///
/// A host that owns the job for the whole print uses [`SessionMachine`]; the
/// blocking [`Session`](crate::Session) lends the job for one call at a time.
pub struct SessionCore<D: StreamDialect, V: ValidatorFactory> {
    dialect: D,
    link: LinkProperties,
    identity: DeviceIdentity,
    capabilities: PrinterCapabilities,
    gate: V,
    config: SessionConfig,
    inbox: Vec<u8>,
    signals: Vec<DeviceSignal>,
    last_status: Option<PrinterStatus>,
    run: Option<Run<D::Encoder, V::Validator>>,
    last_job: Option<JobDetail>,
    in_doubt: bool,
    /// A reply named another model. Never cleared: a session owns one link,
    /// and so one device.
    wrong_model: bool,
    /// Heard printing and not heard to stop. See the module documentation.
    printing: bool,
    /// The running job: the printer reported it began to print,
    printing_seen: bool,
    /// that it began the page now awaited,
    page_busy: bool,
    /// its last word says it is no longer printing,
    stopped: bool,
    /// and some of its replies were no frame.
    garbled: bool,
    read_errors: u8,
    op: Op,
    /// Why the drain or query in progress is being made,
    why: Why,
    /// and what the query has heard so far.
    reply: Option<PrinterStatus>,
    pending: Pending,
    /// Step without being told (`Command::Print`).
    drives_itself: bool,
}

impl<D: StreamDialect, V: ValidatorFactory> SessionCore<D, V> {
    /// Takes every collaborator. Nothing is sent until [`Command::Connect`].
    pub fn new(
        dialect: D,
        link: LinkProperties,
        identity: DeviceIdentity,
        gate: V,
        config: SessionConfig,
    ) -> Self {
        let capabilities = dialect.capabilities(&identity);
        SessionCore {
            dialect,
            link,
            identity,
            capabilities,
            gate,
            config,
            inbox: Vec::new(),
            signals: Vec::new(),
            last_status: None,
            run: None,
            last_job: None,
            in_doubt: false,
            wrong_model: false,
            printing: false,
            printing_seen: false,
            page_busy: false,
            stopped: false,
            garbled: false,
            read_errors: 0,
            op: Op::Idle,
            why: Why::Status,
            reply: None,
            pending: Pending::None,
            drives_itself: false,
        }
    }

    pub fn identity(&self) -> &DeviceIdentity {
        &self.identity
    }

    pub fn capabilities(&self) -> &PrinterCapabilities {
        &self.capabilities
    }

    pub fn last_job(&self) -> Option<&JobDetail> {
        self.last_job.as_ref()
    }

    pub fn needs_acknowledgement(&self) -> bool {
        self.in_doubt
    }

    /// A person looked. Sends nothing.
    pub fn acknowledge_in_doubt(&mut self) {
        self.in_doubt = false;
    }

    /// Carries an unanswered doubt over from an earlier session with the same
    /// printer: nothing is sent until [`acknowledge_in_doubt`]. Call it before
    /// the first command.
    ///
    /// [`acknowledge_in_doubt`]: Self::acknowledge_in_doubt
    pub fn assume_in_doubt(&mut self) {
        self.in_doubt = !flawed!(persisted_doubt_dropped);
    }

    /// Whether the printer may still be printing something we gave up on.
    pub fn may_be_printing(&self) -> bool {
        self.printing
    }

    /// Carries [`may_be_printing`](Self::may_be_printing) over from an earlier
    /// session with the same printer: this one will only listen until it
    /// hears it stop.
    pub fn assume_printing(&mut self) {
        self.printing = true;
    }

    pub fn drain_events(&mut self, out: &mut dyn FnMut(DeviceSignal)) {
        self.signals.drain(..).for_each(out);
    }

    /// Stops a job that has sent nothing. Sends nothing.
    pub fn cancel(&mut self) -> CancelOutcome {
        let preflighting =
            matches!(self.op, Op::Drain(_) | Op::Query(_)) && matches!(self.why, Why::Start { .. });
        match &self.run {
            Some(run) if run.effect_started => CancelOutcome::TooLate,
            None if !preflighting => CancelOutcome::NoJob,
            _ => {
                self.run = None;
                self.idle();
                CancelOutcome::Cancelled
            }
        }
    }

    /// Gives up on whatever is in progress, for a driver whose own bound ran
    /// out. A job that has sent anything is left in doubt.
    pub(crate) fn abandon(&mut self) -> Option<JobOutcome> {
        self.idle();
        let run = self.run.take()?;
        // What the driver gave up on may have happened.
        let outcome = match flawed!(abandoned_unsent_is_clean) {
            true => self.broken(&run, FailureKind::DeadlinePassed, Doubt::Deadline),
            false => JobOutcome::InDoubt(Doubt::Deadline),
        };
        self.settle(&run, &outcome);
        Some(outcome)
    }

    /// Reacts to one input. `job` is needed by `Start`, `Step` and by every
    /// input while a job runs; without it those are ignored.
    pub fn handle(
        &mut self,
        input: Input,
        now: Ticks,
        job: Option<&mut dyn DeviceJob>,
        out: &mut Out,
    ) {
        match input {
            Input::Command(command) => self.command(command, now, job, out),
            Input::Port(PortInput::Done(id, result)) => match self.pending {
                Pending::Effect {
                    id: expected,
                    write,
                } if expected == id || flawed!(any_result_accepted) => {
                    self.answered(write, result, now, job, out);
                }
                // A result nobody is waiting for, such as after a cancel.
                _ => {}
            },
            Input::Port(PortInput::Timer) => self.timer(now, job, out),
            Input::Lapsed(lapse) => self.lapsed(lapse, now, job, out),
        }
    }

    fn lapsed(&mut self, lapse: Lapse, now: Ticks, job: Option<&mut dyn DeviceJob>, out: &mut Out) {
        if flawed!(lapses_ignored) {
            return;
        }
        let pending = match self.pending {
            Pending::Effect { id, write } => Some((id, write)),
            _ => None,
        };
        match lapse {
            Lapse::NotStarted(id) | Lapse::InDoubt { id, .. }
                if pending.is_some_and(|(expected, _)| expected != id) => {}
            Lapse::InDoubt {
                late: Some(result), ..
            } if pending.is_some_and(|(_, write)| late_but_harmless(write, &result)) => {
                let write = pending.is_some_and(|(_, write)| write);
                self.answered(write, result, now, job, out);
            }
            Lapse::NotStarted(_) | Lapse::InDoubt { .. } => self.lost(out),
            Lapse::Abandoned(_) | Lapse::Cancelled(_) | Lapse::CommandLost => {
                // The machine may be half changed: a person decides, whether
                // or not a job was running.
                self.in_doubt |= !flawed!(torn_step_forgotten);
                self.lost(out);
            }
        }
    }

    /// Gives up on whatever is in progress. Nothing is asked again.
    fn lost(&mut self, out: &mut Out) {
        if self.run.is_some() {
            let doubt = match self.op {
                Op::Step(At::Writing { .. }) => Doubt::Write {
                    error: LinkError::Timeout,
                    progress: Progress::AtLeast(0),
                },
                Op::Step(At::Hearing { error, progress }) => Doubt::Write { error, progress },
                _ => Doubt::Deadline,
            };
            return self.finish(JobOutcome::InDoubt(doubt), out);
        }
        let op = core::mem::replace(&mut self.op, Op::Idle);
        self.idle();
        match op {
            Op::Drain(_) | Op::Query(_) => match self.take_why() {
                Why::Status => out.event(Event::Status(Err(DeviceError::Timeout))),
                Why::Start { .. } => self.refuse_start(FailureKind::DeadlinePassed, out),
            },
            Op::Connect => out.event(Event::Connected(Err(DeviceError::Timeout))),
            Op::Step(_) | Op::Idle => {}
        }
    }

    /// The result of the call that was waited for. A result of the other
    /// kind is a failed call.
    fn answered(
        &mut self,
        write: bool,
        result: PortResult,
        now: Ticks,
        job: Option<&mut dyn DeviceJob>,
        out: &mut Out,
    ) {
        self.pending = Pending::None;
        let result = match (write, result) {
            (true, result @ PortResult::Wrote(_)) => result,
            (false, result @ PortResult::Read(_)) => result,
            (true, _) => PortResult::Wrote(Err(WriteError {
                error: LinkError::Protocol,
                progress: Progress::AtLeast(0),
            })),
            (false, _) => PortResult::Read(Err(LinkError::Protocol)),
        };
        self.done(result, now, job, out);
    }

    fn command(
        &mut self,
        command: Command,
        now: Ticks,
        job: Option<&mut dyn DeviceJob>,
        out: &mut Out,
    ) {
        let idle = matches!(self.op, Op::Idle);
        match command {
            Command::Connect => {
                let hello = self.dialect.connect_bytes(&self.identity).to_vec();
                // Connect bytes may reset a printer: not while anything may be
                // on its way to paper, nor while a person has yet to look.
                let held = self.run.is_some() || self.in_doubt || self.wrong_model || self.printing;
                if !idle || held && !flawed!(connect_while_held) {
                    out.event(Event::Connected(Err(DeviceError::Busy)));
                } else if hello.is_empty() {
                    out.event(Event::Connected(Ok(())));
                } else {
                    self.op = Op::Connect;
                    self.write(hello, now.saturating_add(self.config.send), out);
                }
            }
            Command::Status => {
                if !idle || self.run.is_some() || self.in_doubt {
                    // In doubt, not one byte may reach the printer.
                    out.event(Event::Status(Err(DeviceError::Busy)));
                } else if !self.readable() {
                    out.event(Event::Status(Err(DeviceError::Unsupported)));
                } else {
                    self.drain(Why::Status, now, out);
                }
            }
            Command::Start { ticket, limit } => {
                if idle && (self.run.is_none() || flawed!(refused_start_takes_over)) {
                    self.drives_itself = false;
                }
                self.start(ticket, limit, now, job, out);
            }
            Command::Print { ticket, limit } => {
                if idle && self.run.is_none() {
                    self.drives_itself = true;
                }
                self.start(ticket, limit, now, job, out);
            }
            Command::Step => {
                if idle {
                    self.step(now, job, out);
                }
            }
        }
    }

    fn start(
        &mut self,
        ticket: JobTicket,
        limit: Wait,
        now: Ticks,
        job: Option<&mut dyn DeviceJob>,
        out: &mut Out,
    ) {
        let refused = if self.in_doubt && !flawed!(latch_ignored) {
            Some(FailureKind::PreviousJobInDoubt)
        } else if self.run.is_some() || !matches!(self.op, Op::Idle) {
            Some(FailureKind::NotReady)
        } else if limit.is_expired(now) {
            Some(FailureKind::DeadlinePassed)
        } else if job.is_none() {
            Some(FailureKind::JobSource)
        } else {
            None
        };
        if let Some(kind) = refused {
            out.event(Event::Started(Err(Failure::before_effect(kind, None))));
            return;
        }
        let limit = match limit {
            Wait::Until(t) => t,
            // No limit of the caller's; the configured one still applies.
            Wait::NoWait => Ticks(u64::MAX),
        };
        if ticket.validate().is_err() {
            let kind = FailureKind::Rejected(DialectRejection::UnsupportedOption);
            self.refuse_start(kind, out);
            return;
        }
        let why = Why::Start { ticket, limit };
        if self.readable() {
            self.drain(why, now, out);
        } else {
            self.answer(why, None, now, job, out);
        }
    }

    fn refuse_start(&mut self, kind: FailureKind, out: &mut Out) {
        self.drives_itself = false;
        let failure = Failure::before_effect(kind, self.last_status.clone());
        out.event(Event::Started(Err(failure)));
    }

    /// The printer could not be asked.
    fn unasked(&mut self, why: Why, error: DeviceError, out: &mut Out) {
        self.idle();
        match why {
            Why::Status => out.event(Event::Status(Err(error))),
            Why::Start { .. } => self.refuse_start(FailureKind::Unreachable, out),
        }
    }

    fn idle(&mut self) {
        self.op = Op::Idle;
        self.pending = Pending::None;
    }

    fn readable(&self) -> bool {
        self.link.direction == Direction::Bidirectional
    }

    // ---- effects ----------------------------------------------------------

    fn write(&mut self, bytes: Vec<u8>, deadline: Ticks, out: &mut Out) {
        let id = out.effect(PortRequest {
            call: PortCall::Write { bytes },
            deadline,
        });
        self.pending = Pending::Effect { id, write: true };
    }

    /// Asks for whatever bytes are there now. The deadline is one pause
    /// ahead: a host may wait that long for some, and a link handed an
    /// already expired deadline would not look at all.
    fn read(&mut self, now: Ticks, out: &mut Out) {
        let id = out.effect(PortRequest {
            call: PortCall::Read { max: READ_BYTES },
            deadline: now.saturating_add(self.config.poll_pause.max(MIN_READ_WINDOW)),
        });
        self.pending = Pending::Effect { id, write: false };
    }

    fn pause(&mut self, now: Ticks, out: &mut Out) {
        let until = now.saturating_add(self.config.poll_pause);
        out.wake_at(until);
        self.pending = Pending::Pause { since: now, until };
    }

    fn done(
        &mut self,
        result: PortResult,
        now: Ticks,
        job: Option<&mut dyn DeviceJob>,
        out: &mut Out,
    ) {
        match result {
            PortResult::Wrote(result) => self.wrote(result, now, job, out),
            PortResult::Read(result) => {
                let phase = self.phase();
                let heard = self.absorb(result, phase);
                self.heard(heard, now, job, out);
            }
            // `answered` passes nothing else.
            _ => {}
        }
    }

    fn timer(&mut self, now: Ticks, job: Option<&mut dyn DeviceJob>, out: &mut Out) {
        match self.pending {
            // Early, with a clock that is running: wait out the rest. A clock
            // that has not moved at all is taken at its host's word, so that
            // a stopped clock cannot stop the machine; polls are counted.
            Pending::Pause { since, until } if now > since && now < until => out.wake_at(until),
            Pending::Pause { .. } => {
                self.pending = Pending::None;
                match self.op {
                    Op::Drain(drain) => self.listen(drain, now, job, out),
                    Op::Query(query) => self.await_reply(query, now, job, out),
                    Op::Step(_) => self.stepped(now, out),
                    Op::Idle | Op::Connect => {}
                }
            }
            Pending::Turn => {
                self.pending = Pending::None;
                self.step(now, job, out);
            }
            Pending::None | Pending::Effect { .. } => {}
        }
    }

    // ---- replies ----------------------------------------------------------

    fn phase(&self) -> JobPhase {
        match (&self.op, &self.run) {
            (Op::Drain(_), _) => JobPhase::Preflight,
            (Op::Query(_), _) => match self.why {
                Why::Status => JobPhase::Idle,
                Why::Start { .. } => JobPhase::Preflight,
            },
            (Op::Step(At::LastLook { .. }), _) => JobPhase::Preflight,
            (Op::Step(At::Awaiting), Some(run)) => match run.phase {
                Phase::Awaiting { page, last, .. } => JobPhase::Awaiting {
                    page,
                    final_page: last,
                },
                Phase::Sending => JobPhase::Idle,
            },
            (Op::Step(At::FinalLook), _) => JobPhase::Idle,
            (Op::Step(_), Some(run)) => JobPhase::Sending {
                page: run.page_ends,
            },
            _ => JobPhase::Idle,
        }
    }

    fn signal(&mut self, signal: DeviceSignal) {
        if self.signals.len() >= SIGNAL_LIMIT {
            self.signals.remove(0);
        }
        self.signals.push(signal);
    }

    /// Interprets a frame, remembering a changed status and what the report
    /// says about printing.
    fn interpret(&mut self, frame: &D::Frame, phase: JobPhase) -> Report {
        let report = self.dialect.interpret(frame, phase);
        self.wrong_model |= report.model == ModelMatch::Other && !flawed!(other_model_accepted);
        if self.last_status.as_ref() != Some(&report.status) {
            self.last_status = Some(report.status.clone());
            self.signal(DeviceSignal::Status(report.status.clone()));
        }
        match self.op {
            // Before asking: is it printing right now?
            Op::Drain(_) | Op::Query(_) => {
                self.printing =
                    report.status.state == DeviceState::Processing && !report.status.has_error();
            }
            // What is said before the first byte is not about this job.
            Op::Step(At::LastLook { .. }) => {}
            _ => {
                if report.verdict == Verdict::Busy {
                    self.printing_seen = true;
                    self.page_busy = true;
                    self.stopped = false;
                }
                if matches!(
                    report.verdict,
                    Verdict::ReadyForNext | Verdict::Idle | Verdict::Lost | Verdict::Error
                ) || report.status.has_error()
                {
                    self.stopped = true;
                }
            }
        }
        report
    }

    /// The first report in the buffered bytes. Junk before it is skipped, and
    /// remembered.
    fn next_buffered(&mut self, phase: JobPhase) -> Option<Heard> {
        let mut junk = false;
        while !self.inbox.is_empty() {
            let framed = self.dialect.frame_status(&self.inbox);
            let used = framed.consumed.min(self.inbox.len());
            self.inbox.drain(..used);
            match framed.frame {
                Some(Ok(frame)) => return Some(Heard::Report(self.interpret(&frame, phase))),
                Some(Err(_)) => {
                    junk = true;
                    self.garbled = true;
                    if used == 0 {
                        break;
                    }
                }
                None if used == 0 => break,
                None => {}
            }
        }
        if self.inbox.len() > INBOX_LIMIT {
            self.inbox.clear();
            self.garbled = true;
            return Some(Heard::Garbage);
        }
        (junk && self.inbox.is_empty()).then_some(Heard::Garbage)
    }

    /// Takes in the result of one read. An empty read, a `Timeout` or a
    /// tolerated failure only means "nothing yet".
    fn absorb(&mut self, result: Result<Vec<u8>, LinkError>, phase: JobPhase) -> Heard {
        match result {
            Ok(bytes) => {
                self.read_errors = 0;
                if bytes.is_empty() {
                    return Heard::Nothing;
                }
                self.inbox
                    .extend_from_slice(&bytes[..bytes.len().min(READ_BYTES)]);
                self.next_buffered(phase).unwrap_or(Heard::Nothing)
            }
            Err(LinkError::Timeout) => Heard::Nothing,
            Err(error @ (LinkError::Disconnected | LinkError::Closed)) => Heard::Link(error),
            Err(error) => {
                self.inbox.clear();
                self.read_errors = self.read_errors.saturating_add(1);
                if self.read_errors >= self.config.read_errors {
                    Heard::Link(error)
                } else {
                    Heard::Nothing
                }
            }
        }
    }

    fn heard(&mut self, heard: Heard, now: Ticks, job: Option<&mut dyn DeviceJob>, out: &mut Out) {
        match self.op {
            Op::Drain(drain) => self.drained(drain, heard, now, job, out),
            Op::Query(query) => self.replied(query, heard, now, job, out),
            Op::Step(at) => self.step_heard(at, heard, now, job, out),
            Op::Idle | Op::Connect => {}
        }
    }

    // ---- drain and query --------------------------------------------------

    fn drain(&mut self, why: Why, now: Ticks, out: &mut Out) {
        self.read_errors = 0;
        self.why = why;
        let drain = Drain {
            began: now,
            heard: now,
            reads: 0,
        };
        self.listen(drain, now, None, out);
    }

    fn take_why(&mut self) -> Why {
        core::mem::replace(&mut self.why, Why::Status)
    }

    /// The most reads one drain makes, whatever the clock does.
    fn drain_reads(&self) -> u32 {
        let pause = self.config.poll_pause.as_micros().max(1);
        let by_time =
            u32::try_from(self.config.drain_max.as_micros() / pause).unwrap_or(u32::MAX - 16);
        by_time.saturating_add(16).min(self.config.max_polls)
    }

    fn listen(
        &mut self,
        mut drain: Drain,
        now: Ticks,
        job: Option<&mut dyn DeviceJob>,
        out: &mut Out,
    ) {
        let bound = self.drain_reads();
        // A frame heard here is read as preflight's.
        self.op = Op::Drain(drain);
        while now.saturating_since(drain.heard) < self.config.drain_quiet
            && now.saturating_since(drain.began) < self.config.drain_max
            && drain.reads < bound
        {
            drain.reads += 1;
            match self.next_buffered(JobPhase::Preflight) {
                Some(Heard::Report(_)) => drain.heard = now,
                Some(_) => {}
                None => {
                    self.op = Op::Drain(drain);
                    return self.read(now, out);
                }
            }
        }
        self.inbox.clear();
        self.op = Op::Idle;
        let why = self.take_why();
        if self.printing && !flawed!(busy_latch_ignored) {
            // Heard printing, not heard to stop: nothing is written.
            match why {
                Why::Status => out.event(Event::Status(Err(DeviceError::Busy))),
                Why::Start { .. } => self.refuse_start(FailureKind::NotReady, out),
            }
            return;
        }
        let polls_idle = self.dialect.status_model(&self.identity).poll_idle;
        if matches!(why, Why::Start { .. }) && !polls_idle {
            return self.answer(why, None, now, job, out);
        }
        self.dialect.reset_framing();
        self.why = why;
        self.reply = None;
        let query = Query {
            attempt: 0,
            round: 0,
            deadline: now,
            polls: 0,
        };
        self.ask(query, now, job, out);
    }

    fn drained(
        &mut self,
        mut drain: Drain,
        heard: Heard,
        now: Ticks,
        job: Option<&mut dyn DeviceJob>,
        out: &mut Out,
    ) {
        match heard {
            Heard::Report(_) => {
                drain.heard = now;
                self.listen(drain, now, job, out);
            }
            Heard::Garbage => self.listen(drain, now, job, out),
            Heard::Nothing => self.pause(now, out),
            Heard::Link(error) => {
                // A printer that went away keeps nothing to disturb.
                if error == LinkError::Disconnected {
                    self.printing = false;
                }
                self.inbox.clear();
                let why = self.take_why();
                self.unasked(why, error.into(), out);
            }
        }
    }

    /// Writes the next request of the query, or finishes it.
    fn ask(
        &mut self,
        mut query: Query,
        now: Ticks,
        job: Option<&mut dyn DeviceJob>,
        out: &mut Out,
    ) {
        self.op = Op::Query(query);
        let phase = self.phase();
        if query.round < QUERY_ROUNDS {
            let mut request = vec![0; MIN_CHUNK.max(self.config.chunk_bytes.min(READ_BYTES * 2))];
            if let Some(len) = self
                .dialect
                .status_request(&self.identity, phase, &mut request)
            {
                if len > request.len() {
                    return self.ask_failed(query, DeviceError::Protocol, now, job, out);
                }
                request.truncate(len);
                let deadline = now.saturating_add(self.config.status);
                query.deadline = deadline;
                query.polls = 0;
                self.op = Op::Query(query);
                return self.write(request, deadline, out);
            }
        }
        let why = self.take_why();
        let status = self.reply.take();
        self.answer(why, status, now, job, out);
    }

    /// Asks again from the start, or gives the printer up as unreachable.
    fn ask_failed(
        &mut self,
        mut query: Query,
        error: DeviceError,
        now: Ticks,
        job: Option<&mut dyn DeviceJob>,
        out: &mut Out,
    ) {
        query.attempt = query.attempt.saturating_add(1);
        if query.attempt < self.config.status_attempts {
            query.round = 0;
            self.dialect.reset_framing();
            return self.ask(query, now, job, out);
        }
        let why = self.take_why();
        self.unasked(why, error, out);
    }

    fn await_reply(
        &mut self,
        query: Query,
        now: Ticks,
        job: Option<&mut dyn DeviceJob>,
        out: &mut Out,
    ) {
        self.op = Op::Query(query);
        let phase = self.phase();
        match self.next_buffered(phase) {
            Some(heard) => self.replied(query, heard, now, job, out),
            None => self.read(now, out),
        }
    }

    fn replied(
        &mut self,
        mut query: Query,
        heard: Heard,
        now: Ticks,
        job: Option<&mut dyn DeviceJob>,
        out: &mut Out,
    ) {
        match heard {
            Heard::Report(report) => {
                self.reply = Some(report.status);
                query.round += 1;
                self.ask(query, now, job, out);
            }
            Heard::Nothing | Heard::Garbage => {
                query.polls += 1;
                self.op = Op::Query(query);
                if query.polls >= self.config.max_polls || now >= query.deadline {
                    self.ask_failed(query, DeviceError::Timeout, now, job, out);
                } else {
                    self.pause(now, out);
                }
            }
            Heard::Link(error) => {
                let why = self.take_why();
                self.unasked(why, error.into(), out);
            }
        }
    }

    /// The printer has said what it had to say.
    fn answer(
        &mut self,
        why: Why,
        status: Option<PrinterStatus>,
        now: Ticks,
        job: Option<&mut dyn DeviceJob>,
        out: &mut Out,
    ) {
        self.idle();
        let (ticket, limit) = match why {
            Why::Status => {
                out.event(Event::Status(status.ok_or(DeviceError::Unsupported)));
                return;
            }
            Why::Start { ticket, limit } => (ticket, limit),
        };
        let Some(job) = job else {
            return self.refuse_start(FailureKind::JobSource, out);
        };
        match self.preflight(job, &ticket, status, limit) {
            Ok(run) => {
                self.run = Some(run);
                self.printing_seen = false;
                self.page_busy = false;
                self.stopped = false;
                self.garbled = false;
                out.event(Event::Started(Ok(())));
                self.next_turn(now, out);
            }
            Err(kind) => self.refuse_start(kind, out),
        }
    }

    // ---- preflight --------------------------------------------------------

    /// The first medium that satisfies the request and is what is loaded.
    fn choose_media(
        &self,
        request: &MediaRequest,
        status: Option<&PrinterStatus>,
    ) -> Result<(ResolvedMedia, Option<u8>), FailureKind> {
        let mut media = self.capabilities.media.clone();
        media.loaded = status.and_then(|s| s.loaded_media.clone());
        if status.is_some() && media.loaded.is_none() {
            return Err(FailureKind::WrongMedia);
        }
        // The request chooses; what is loaded must then be that very piece:
        // a die-cut label is not a roll of the same width.
        let chosen = media
            .resolve(request)
            .into_iter()
            .find(|r| {
                media
                    .loaded
                    .as_ref()
                    .is_none_or(|loaded| same_piece(loaded, &r.media))
            })
            .ok_or(FailureKind::WrongMedia)?;
        // The gate can only compare the width of a continuous roll, so it is
        // told of nothing else and claims no check.
        let mm = media
            .loaded
            .as_ref()
            .filter(|m| {
                matches!(m.length, MediaLength::Continuous { .. }) || flawed!(die_cut_is_a_roll)
            })
            .and_then(|m| u8::try_from(m.width.0 / 100).ok());
        Ok((chosen, mm))
    }

    /// Encodes the whole job into a validator and writes nothing.
    fn dry_run(
        &self,
        encoder: &mut D::Encoder,
        job: &mut dyn DeviceJob,
        expect: &Expectations,
    ) -> Result<(), FailureKind> {
        let mut validator = self.gate.for_job(expect).map_err(gate_failure)?;
        let mut chunk = vec![0; self.config.chunk_bytes.max(MIN_CHUNK)];
        for _ in 0..MAX_CHUNKS {
            match encoder.next(job, &mut chunk).map_err(encode_failure)? {
                Emit::Bytes { len, .. } => {
                    let bytes = chunk
                        .get(..len)
                        .filter(|b| !b.is_empty())
                        .ok_or(invalid("length"))?;
                    validator.push(bytes).map_err(gate_failure)?;
                }
                Emit::Done => {
                    let summary = validator.finish().map_err(gate_failure)?;
                    let lines_match = expect
                        .raster_lines
                        .is_none_or(|n| n == summary.raster_lines);
                    return if summary.pages == expect.pages && lines_match {
                        Ok(())
                    } else {
                        Err(invalid("count"))
                    };
                }
            }
        }
        Err(invalid("endless"))
    }

    /// Everything between the status and the first job byte.
    fn preflight(
        &mut self,
        job: &mut dyn DeviceJob,
        ticket: &JobTicket,
        status: Option<PrinterStatus>,
        limit: Ticks,
    ) -> Result<Run<D::Encoder, V::Validator>, FailureKind> {
        // First, because nothing another model says about itself can be
        // judged by this dialect. A link that cannot be read cannot be
        // checked; such a job is at best `Sent`.
        if self.wrong_model {
            return Err(FailureKind::WrongModel);
        }
        if status.as_ref().is_some_and(|s| !s.is_ready()) && !flawed!(readiness_unchecked) {
            return Err(FailureKind::NotReady);
        }
        let (media, loaded_width_mm) = self.choose_media(&ticket.media, status.as_ref())?;

        let page_count = job.page_count();
        if page_count == 0 || page_count > MAX_PAGES {
            return Err(FailureKind::Rejected(DialectRejection::EmptyPage));
        }
        let mut specs: Vec<RasterSpec> = Vec::new();
        for index in 0..page_count {
            match job.open_page(index).map_err(|_| FailureKind::JobSource)? {
                PageData::Rows(source) => specs.push(source.spec()),
                PageData::Encoded { .. } => {
                    return Err(FailureKind::Rejected(DialectRejection::UnsupportedInput))
                }
            }
        }
        let tag: JobTag = *job.tag();
        let header = JobHeader {
            tag: &tag,
            page_count,
            page_specs: &specs,
        };
        let mut expect = self.dialect.expectations(&header, &media, ticket);
        expect.loaded_width_mm = loaded_width_mm;

        let mut rehearsal = self
            .dialect
            .begin_job(&header, &media, ticket)
            .map_err(FailureKind::Rejected)?;
        if !flawed!(dry_run_skipped) {
            self.dry_run(&mut rehearsal, job, &expect)?;
        }

        let encoder = self
            .dialect
            .begin_job(&header, &media, ticket)
            .map_err(FailureKind::Rejected)?;
        let validator = self.gate.for_job(&expect).map_err(gate_failure)?;
        let model = self.dialect.status_model(&self.identity);
        Ok(Run {
            tag,
            encoder,
            validator,
            phase: Phase::Sending,
            caller_limit: limit,
            limit,
            effect_started: false,
            bytes_accepted: 0,
            pages_completed: 0,
            page_ends: 0,
            total_pages: expect.pages,
            reported: (model.completion == Completion::Reported
                || flawed!(inferred_taken_as_report)
                    && model.completion == Completion::InferredFromIdle)
                && (self.readable() || flawed!(direction_ignored)),
        })
    }

    // ---- steps ------------------------------------------------------------

    fn step(&mut self, now: Ticks, job: Option<&mut dyn DeviceJob>, out: &mut Out) {
        let Some(run) = self.run.as_ref() else {
            out.event(Event::Stepped(Step::Idle));
            return;
        };
        if job.as_deref().is_some_and(|job| !run.is_for(job)) {
            return self.foreign_job(out);
        }
        if now >= run.limit && !run.all_confirmed() {
            return self.fail(FailureKind::DeadlinePassed, Doubt::Deadline, out);
        }
        match run.phase {
            Phase::Sending => {
                let at = if !self.readable() {
                    None
                } else if !run.effect_started {
                    Some(At::LastLook { count: 0 })
                } else if !run.all_confirmed() {
                    // Once every page is confirmed, a failed read changes
                    // nothing, so none is made.
                    Some(At::Sending)
                } else {
                    None
                };
                match at {
                    Some(at) => self.look(at, now, job, out),
                    None => self.send_chunk(now, job, out),
                }
            }
            Phase::Awaiting { .. } => self.look(At::Awaiting, now, job, out),
        }
    }

    /// The defect that asks a printing printer how it is.
    #[cfg(not(test))]
    fn query_in_job(&mut self, _now: Ticks, _out: &mut Out) {}

    #[cfg(test)]
    fn query_in_job(&mut self, now: Ticks, out: &mut Out) {
        let mut request = vec![0; MIN_CHUNK];
        let id = self.identity.clone();
        self.dialect.reset_framing();
        let asked = self
            .dialect
            .status_request(&id, JobPhase::Idle, &mut request);
        request.truncate(asked.unwrap_or(0));
        let len = request.len();
        self.op = Op::Step(At::Writing {
            len,
            boundary: Boundary::MidCommand,
        });
        self.write(request, now.saturating_add(self.config.send), out);
    }

    /// Looks for one report: in the buffer, else with one read.
    fn look(&mut self, at: At, now: Ticks, job: Option<&mut dyn DeviceJob>, out: &mut Out) {
        self.op = Op::Step(at);
        let phase = self.phase();
        match self.next_buffered(phase) {
            Some(heard) => self.step_heard(at, heard, now, job, out),
            None => self.read(now, out),
        }
    }

    /// The step is over and the job goes on.
    fn stepped(&mut self, now: Ticks, out: &mut Out) {
        self.idle();
        out.event(Event::Stepped(Step::Working));
        self.next_turn(now, out);
    }

    fn next_turn(&mut self, now: Ticks, out: &mut Out) {
        if self.drives_itself {
            self.pending = Pending::Turn;
            out.wake_at(now);
        }
    }

    fn step_heard(
        &mut self,
        at: At,
        heard: Heard,
        now: Ticks,
        job: Option<&mut dyn DeviceJob>,
        out: &mut Out,
    ) {
        match at {
            At::Sending => match heard {
                Heard::Report(report) => {
                    if report.verdict == Verdict::PageDone && self.counts_completion() {
                        // Nothing was waiting for a completion.
                        return self.finish(JobOutcome::InDoubt(Doubt::BadStatus), out);
                    }
                    match self.terminal(&report) {
                        Some(outcome) => self.finish(outcome, out),
                        None => self.send_chunk(now, job, out),
                    }
                }
                Heard::Nothing | Heard::Garbage => self.send_chunk(now, job, out),
                Heard::Link(e) => self.finish(JobOutcome::InDoubt(Doubt::Read(e)), out),
            },
            At::LastLook { count } => match heard {
                // It is printing something: not ours, since nothing was sent.
                Heard::Report(report)
                    if report.verdict == Verdict::Busy && !flawed!(last_look_busy_ignored) =>
                {
                    self.printing = true;
                    self.fail(FailureKind::NotReady, Doubt::HeldByDevice, out)
                }
                Heard::Report(report) => match self.terminal(&report) {
                    Some(outcome) => self.finish(outcome, out),
                    None if count + 1 < LAST_LOOK => {
                        self.look(At::LastLook { count: count + 1 }, now, job, out)
                    }
                    None => self.send_chunk(now, job, out),
                },
                Heard::Link(e @ (LinkError::Disconnected | LinkError::Closed)) => {
                    self.fail(FailureKind::Unreachable, Doubt::Read(e), out)
                }
                _ => self.send_chunk(now, job, out),
            },
            At::Hearing { error, progress } => {
                self.finish(JobOutcome::InDoubt(Doubt::Write { error, progress }), out)
            }
            At::Awaiting => self.awaited(heard, now, out),
            At::FinalLook => {
                let outcome = match heard {
                    Heard::Report(report) => self.terminal(&report),
                    _ => None,
                };
                let sent = match flawed!(accepted_is_printed) {
                    true => JobOutcome::Printed,
                    false => JobOutcome::Sent,
                };
                self.finish(outcome.unwrap_or(sent), out);
            }
            At::Writing { .. } => {}
        }
    }

    /// Whether a "completed" report heard now is about this job.
    fn counts_completion(&self) -> bool {
        self.page_busy
            || flawed!(busy_counts_for_every_page) && self.printing_seen
            || !self.dialect.completion_needs_busy()
            || flawed!(stale_completion_counted)
    }

    /// What a report says whatever the phase. `Some` ends the job.
    fn terminal(&self, report: &Report) -> Option<JobOutcome> {
        let run = self.run.as_ref()?;
        if report.model == ModelMatch::Other && !flawed!(other_model_accepted) {
            return Some(self.broken(run, FailureKind::WrongModel, Doubt::BadStatus));
        }
        match report.verdict {
            Verdict::Lost => Some(self.broken(run, FailureKind::Unreachable, Doubt::TurnedOff)),
            // The printer may still hold the data and print it later.
            Verdict::Hold if !flawed!(hold_ignored) => {
                Some(self.broken(run, FailureKind::NotReady, Doubt::HeldByDevice))
            }
            verdict if verdict == Verdict::Error || report.status.has_error() => {
                Some(JobOutcome::Failed(Failure {
                    kind: FailureKind::ReportedByDevice,
                    effect_started: run.effect_started,
                    pages_completed: run.pages_completed,
                    status: Some(report.status.clone()),
                }))
            }
            _ => None,
        }
    }

    /// One report, or none, of the page that is out.
    fn awaited(&mut self, heard: Heard, now: Ticks, out: &mut Out) {
        let config = self.config;
        let counts = self.counts_completion();
        let Some(Phase::Awaiting {
            page,
            copy,
            last,
            mut done,
            mut deadline,
            mut polls,
            mut extensions,
        }) = self.run.as_ref().map(|r| r.phase)
        else {
            return self.stepped(now, out);
        };
        // The last page is confirmed: only a courtesy report is missing, and
        // nothing that happens now changes what was printed.
        let confirmed = done && last;
        let report = match heard {
            Heard::Link(e) if !confirmed => {
                return self.finish(JobOutcome::InDoubt(Doubt::Read(e)), out)
            }
            Heard::Link(_) => return self.back_to_sending(now, out),
            Heard::Report(report) => Some(report),
            Heard::Nothing | Heard::Garbage => None,
        };
        let quiet = report.is_none();
        let mut completion = false;
        if let Some(report) = report {
            match self.terminal(&report) {
                Some(_) if confirmed => return self.back_to_sending(now, out),
                Some(outcome) => return self.finish(outcome, out),
                None => {}
            }
            let Some(run) = self.run.as_mut() else { return };
            match report.verdict {
                Verdict::PageDone | Verdict::JobDone if !counts => {}
                Verdict::PageDone | Verdict::JobDone if done => {
                    return self.finish(JobOutcome::InDoubt(Doubt::BadStatus), out)
                }
                Verdict::PageDone | Verdict::JobDone => {
                    done = true;
                    completion = true;
                    run.pages_completed = run.pages_completed.saturating_add(1);
                    // Now only the "ready" report is awaited.
                    let grace = if last { config.tail } else { config.status };
                    deadline = now.saturating_add(grace).min(run.limit);
                    polls = 0;
                    self.signal(DeviceSignal::PageDone { page, copy });
                }
                Verdict::ReadyForNext if done => return self.back_to_sending(now, out),
                Verdict::Extend if extensions < config.max_extensions => {
                    extensions += 1;
                    run.limit = run
                        .limit
                        .saturating_add(config.completion)
                        .min(run.caller_limit);
                    deadline = deadline.saturating_add(config.completion).min(run.limit);
                    polls = 0;
                }
                _ => {}
            }
        }
        // Reports count too, so that a printer that never stops talking
        // cannot hold the job.
        if !completion {
            polls = polls.saturating_add(1);
        }
        if !completion
            && (polls >= config.max_polls && !flawed!(polls_unbounded) || now >= deadline)
        {
            if done && last {
                return self.back_to_sending(now, out);
            }
            let doubt = if self.garbled {
                Doubt::BadStatus
            } else {
                Doubt::NoCompletion
            };
            return self.finish(JobOutcome::InDoubt(doubt), out);
        }
        if let Some(run) = self.run.as_mut() {
            run.phase = Phase::Awaiting {
                page,
                copy,
                last,
                done,
                deadline,
                polls,
                extensions,
            };
        }
        if quiet {
            self.pause(now, out);
        } else {
            self.stepped(now, out);
        }
    }

    fn back_to_sending(&mut self, now: Ticks, out: &mut Out) {
        // The next page has to be heard to start on its own account.
        self.page_busy = false;
        if let Some(run) = self.run.as_mut() {
            run.phase = Phase::Sending;
        }
        self.stepped(now, out);
    }

    /// Writes the next chunk, if the gate lets it through.
    fn send_chunk(&mut self, now: Ticks, job: Option<&mut dyn DeviceJob>, out: &mut Out) {
        let config = self.config;
        let (Some(run), Some(job)) = (self.run.as_mut(), job) else {
            return self.fail(FailureKind::JobSource, Doubt::JobSource, out);
        };
        if !run.is_for(job) {
            return self.foreign_job(out);
        }
        let mut chunk = vec![0; config.chunk_bytes.max(MIN_CHUNK)];
        let (len, boundary) = match run.encoder.next(job, &mut chunk) {
            Ok(Emit::Bytes { len, boundary }) => (len, boundary),
            Ok(Emit::Done) => return self.all_sent(now, out),
            Err(error) => {
                let doubt = match error {
                    EncodeError::Source(_) => Doubt::JobSource,
                    _ => Doubt::Encoder,
                };
                return self.fail(encode_failure(error), doubt, out);
            }
        };
        if len == 0 || len > chunk.len() {
            return self.fail(invalid("length"), Doubt::Encoder, out);
        }
        chunk.truncate(len);
        // The gate: a chunk the validator refuses is never written.
        if let Err(error) = run.validator.push(&chunk) {
            return self.fail(gate_failure(error), Doubt::Encoder, out);
        }
        if !run.effect_started {
            // The whole job's clock starts with its first byte.
            let more = config
                .job_per_page
                .saturating_mul(run.total_pages.saturating_sub(1));
            run.limit = run
                .caller_limit
                .min(now.saturating_add(config.job.saturating_add(more)));
        }
        let deadline = now.saturating_add(config.send).min(run.limit);
        // The point of no return.
        run.effect_started = true;
        self.op = Op::Step(At::Writing { len, boundary });
        self.write(chunk, deadline, out);
    }

    fn wrote(
        &mut self,
        result: Result<(), WriteError>,
        now: Ticks,
        job: Option<&mut dyn DeviceJob>,
        out: &mut Out,
    ) {
        match self.op {
            Op::Connect => {
                self.op = Op::Idle;
                let result = result.map_err(|e| DeviceError::from(e.error));
                out.event(Event::Connected(result));
            }
            Op::Query(query) => match result {
                Ok(()) => self.await_reply(query, now, job, out),
                Err(e) if e.error == LinkError::Disconnected => {
                    let why = self.take_why();
                    self.unasked(why, e.error.into(), out);
                }
                Err(e) => self.ask_failed(query, e.error.into(), now, job, out),
            },
            Op::Step(At::Writing { len, boundary }) => match result {
                Ok(()) => self.accepted(len, boundary, now, out),
                Err(WriteError { error, progress }) => {
                    // Never written again, whatever the progress says. One
                    // look, to hear whether the printer stopped.
                    if flawed!(failed_write_repeated) {
                        return self.accepted(len, boundary, now, out);
                    }
                    if self.readable() && error != LinkError::Disconnected {
                        self.look(At::Hearing { error, progress }, now, job, out);
                    } else {
                        let doubt = Doubt::Write { error, progress };
                        let outcome = match flawed!(failure_after_bytes_is_clean) {
                            true => JobOutcome::Failed(Failure::before_effect(
                                FailureKind::Unreachable,
                                None,
                            )),
                            false => JobOutcome::InDoubt(doubt),
                        };
                        self.finish(outcome, out);
                    }
                }
            },
            _ => {}
        }
    }

    fn accepted(&mut self, len: usize, boundary: Boundary, now: Ticks, out: &mut Out) {
        let completion = self.config.completion;
        if let Some(run) = self.run.as_mut() {
            run.bytes_accepted = run.bytes_accepted.saturating_add(len as u64);
            if let Boundary::PageEnd { page, copy } = boundary {
                run.page_ends = run.page_ends.saturating_add(1);
                let streamed = flawed!(stream_pages_unawaited);
                if run.reported && !streamed {
                    run.phase = Phase::Awaiting {
                        page,
                        copy,
                        last: run.page_ends >= run.total_pages,
                        done: false,
                        deadline: now.saturating_add(completion).min(run.limit),
                        polls: 0,
                        extensions: 0,
                    };
                }
            }
        }
        let sending = self.run.as_ref().is_some_and(|r| r.phase == Phase::Sending);
        if flawed!(queries_while_printing) && sending && boundary != Boundary::MidCommand {
            return self.query_in_job(now, out);
        }
        self.stepped(now, out);
    }

    /// Every chunk is out and no report is awaited any more.
    fn all_sent(&mut self, now: Ticks, out: &mut Out) {
        let readable = self.readable();
        let Some(run) = self.run.as_mut() else { return };
        if run.validator.finish().is_err() {
            return self.fail(invalid("finish"), Doubt::Encoder, out);
        }
        if run.reported {
            // Each page was already reported complete.
            let outcome =
                if run.pages_completed == run.total_pages || flawed!(missing_pages_are_printed) {
                    JobOutcome::Printed
                } else {
                    JobOutcome::InDoubt(Doubt::NoCompletion)
                };
            return self.finish(outcome, out);
        }
        // Look once for an error the printer may already have sent.
        if readable {
            self.look(At::FinalLook, now, None, out);
        } else {
            let outcome = match flawed!(accepted_is_printed) {
                true => JobOutcome::Printed,
                false => JobOutcome::Sent,
            };
            self.finish(outcome, out);
        }
    }

    // ---- the end ----------------------------------------------------------

    /// A failure: clean if nothing was sent, else in doubt.
    fn broken(
        &self,
        run: &Run<D::Encoder, V::Validator>,
        kind: FailureKind,
        doubt: Doubt,
    ) -> JobOutcome {
        if run.effect_started && !flawed!(failure_after_bytes_is_clean) {
            JobOutcome::InDoubt(doubt)
        } else {
            JobOutcome::Failed(Failure::before_effect(kind, self.last_status.clone()))
        }
    }

    fn fail(&mut self, kind: FailureKind, doubt: Doubt, out: &mut Out) {
        if let Some(run) = self.run.as_ref() {
            let outcome = self.broken(run, kind, doubt);
            self.finish(outcome, out);
        }
    }

    /// The job handed in is not the one that is running. Nothing more is
    /// written, and what reached the paper is for a person to see.
    fn foreign_job(&mut self, out: &mut Out) {
        self.finish(JobOutcome::InDoubt(Doubt::JobSource), out);
    }

    /// Records the end of a job, and what it leaves behind.
    fn settle(&mut self, run: &Run<D::Encoder, V::Validator>, outcome: &JobOutcome) {
        let doubt = match outcome {
            JobOutcome::InDoubt(d) => Some(*d),
            _ => None,
        };
        // Once a byte has gone, anything short of success needs a person,
        // even a failure the printer reported itself.
        self.in_doubt |=
            doubt.is_some() || matches!(outcome, JobOutcome::Failed(f) if f.effect_started);
        if let Some(doubt) = doubt {
            let gone = matches!(
                doubt,
                Doubt::Write {
                    error: LinkError::Disconnected,
                    ..
                } | Doubt::Read(LinkError::Disconnected)
            );
            let timed_out = matches!(
                doubt,
                Doubt::Deadline | Doubt::NoCompletion | Doubt::BadStatus
            );
            let all_sent = run.page_ends >= run.total_pages;
            // It started and was not heard to stop; or all of it was sent and
            // then silence: it may yet be printing.
            self.printing = !gone && !self.stopped && (self.printing_seen || all_sent && timed_out);
        }
        self.last_job = Some(JobDetail {
            pages_completed: run.pages_completed,
            bytes_accepted: run.bytes_accepted,
            last_status: self.last_status.clone(),
            doubt,
        });
        self.inbox.clear();
    }

    fn finish(&mut self, outcome: JobOutcome, out: &mut Out) {
        self.idle();
        self.drives_itself = false;
        if let Some(run) = self.run.take() {
            self.settle(&run, &outcome);
            out.event(Event::Stepped(Step::Finished(outcome)));
        }
    }
}

/// Whether the loaded medium and the chosen one are the same piece: width,
/// kind of supply, length (of a cut piece) and outline. A roll's length range
/// is the driver's business, not the loaded report's.
fn same_piece(loaded: &Media, chosen: &Media) -> bool {
    let length = match (loaded.length, chosen.length) {
        (MediaLength::Fixed(a), MediaLength::Fixed(b)) => a == b,
        (MediaLength::Continuous { .. }, MediaLength::Continuous { .. }) => true,
        _ => false,
    };
    loaded.width == chosen.width
        && (flawed!(media_by_width_only)
            || (length
                && core::mem::discriminant(&loaded.form) == core::mem::discriminant(&chosen.form)
                && loaded.shape == chosen.shape))
}

/// A read that came back at its deadline with nothing is what a waiting link
/// does: it consumed nothing and says nothing. A failed write is taken at its
/// word, which is already doubt. Every other late result is in doubt.
fn late_but_harmless(write: bool, result: &PortResult) -> bool {
    match result {
        PortResult::Read(Ok(bytes)) => !write && (bytes.is_empty() || flawed!(late_reply_believed)),
        PortResult::Read(Err(LinkError::Timeout)) => !write,
        PortResult::Wrote(Err(_)) => write,
        _ => flawed!(late_write_believed),
    }
}

/// A session and the job it prints, as an [`effect_machine::Machine`].
///
/// A host sends [`Command`]s, performs the [`PortRequest`]s that come out
/// (only `Write` and `Read`), and hands each result back. It can be driven by
/// [`host_ports::effect::run_blocking`] or by a shell that may not block.
pub struct SessionMachine<D: StreamDialect, V: ValidatorFactory, J> {
    core: SessionCore<D, V>,
    job: J,
}

impl<D: StreamDialect, V: ValidatorFactory, J: DeviceJob> SessionMachine<D, V, J> {
    pub fn new(core: SessionCore<D, V>, job: J) -> Self {
        SessionMachine { core, job }
    }

    pub fn core(&self) -> &SessionCore<D, V> {
        &self.core
    }

    /// For `cancel` and `acknowledge_in_doubt`, which send nothing.
    pub fn core_mut(&mut self) -> &mut SessionCore<D, V> {
        &mut self.core
    }

    /// The session and job, to print another with the same session.
    pub fn into_parts(self) -> (SessionCore<D, V>, J) {
        (self.core, self.job)
    }
}

impl<D: StreamDialect, V: ValidatorFactory, J: DeviceJob> Machine for SessionMachine<D, V, J> {
    type Input = Input;
    type Effect = PortRequest;
    type Event = Event;

    fn lapsed(lapsed: Lapsed<Input>) -> Input {
        lapse_input(lapsed)
    }

    fn handle(&mut self, input: Input, now: Ticks, out: &mut Out) {
        self.core.handle(input, now, Some(&mut self.job), out);
    }
}
