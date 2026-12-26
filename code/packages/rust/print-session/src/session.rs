//! The blocking form: [`SessionCore`] run on the calling thread over one
//! link.
//!
//! Each method sends one [`Command`] and performs the machine's effects until
//! it answers. Nothing is decided here.

// Outcomes carry the printer's status inline, so they are large and rare.
#![allow(clippy::large_enum_variant, clippy::result_large_err)]

use alloc::vec;

use device_link::{ByteLink, LinkError};
use effect_machine::{run_blocking, Driver, EffectId, End, Lapsed, Machine, Outbox};
use host_ports::effect::{PortCall, PortInput, PortRequest, PortResult, MAX_READ};
use mono_clock::{MonoClock, Pacer, Ticks, Wait};
use printer_dialect::{StreamDialect, ValidatorFactory};
use printer_model::{
    CancelOutcome, DeviceError, DeviceIdentity, DeviceJob, DeviceSignal, Failure, FailureKind,
    JobTag, JobTicket, PrintDevice, PrinterCapabilities, PrinterStatus, Reconcile, StartError,
    Step,
};

use crate::machine::{lapse_input, Command, Event, Input, SessionCore};
use crate::{JobDetail, SessionConfig};

/// A printer reached through one link.
pub struct Session<D: StreamDialect, L, C, P, V: ValidatorFactory> {
    core: SessionCore<D, V>,
    link: L,
    clock: C,
    pacer: P,
    out: Outbox<PortRequest, Event>,
    config: SessionConfig,
    /// The connect bytes have gone, or there are none.
    connected: bool,
}

/// The core with its job lent for one call.
struct Lent<'a, 'j, D: StreamDialect, V: ValidatorFactory> {
    core: &'a mut SessionCore<D, V>,
    job: Option<&'a mut (dyn DeviceJob + 'j)>,
}

impl<D: StreamDialect, V: ValidatorFactory> Machine for Lent<'_, '_, D, V> {
    type Input = Input;
    type Effect = PortRequest;
    type Event = Event;

    fn lapsed(lapsed: Lapsed<Input>) -> Input {
        lapse_input(lapsed)
    }

    fn handle(&mut self, input: Input, now: Ticks, out: &mut Outbox<PortRequest, Event>) {
        match self.job.as_mut() {
            Some(job) => self.core.handle(input, now, Some(&mut **job), out),
            None => self.core.handle(input, now, None, out),
        }
    }
}

/// Which command an event answers.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Connect,
    Status,
    Start,
    Step,
}

fn kind(command: &Command) -> Kind {
    match command {
        Command::Connect => Kind::Connect,
        Command::Status => Kind::Status,
        Command::Start { .. } | Command::Print { .. } => Kind::Start,
        Command::Step => Kind::Step,
    }
}

fn answer_kind(event: &Event) -> Kind {
    match event {
        Event::Connected(_) => Kind::Connect,
        Event::Status(_) => Kind::Status,
        Event::Started(_) => Kind::Start,
        Event::Stepped(_) => Kind::Step,
    }
}

/// Performs the two byte calls the session makes, and keeps its answer.
struct Host<'a, L, C, P> {
    link: &'a mut L,
    clock: &'a C,
    pacer: &'a mut P,
    answer: Option<Event>,
}

impl<M, L, C, P> Driver<M> for Host<'_, L, C, P>
where
    M: Machine<Input = Input, Effect = PortRequest, Event = Event>,
    L: ByteLink,
    C: MonoClock,
    P: Pacer,
{
    fn now(&mut self) -> Ticks {
        self.clock.now()
    }

    fn perform(&mut self, id: EffectId, effect: PortRequest) -> Input {
        let result = match effect.call {
            PortCall::Write { bytes } => {
                PortResult::Wrote(self.link.write(&bytes, Wait::Until(effect.deadline)))
            }
            PortCall::Read { max } => {
                let mut buf = vec![0; max.min(MAX_READ)];
                PortResult::Read(self.link.read(&mut buf, Wait::NoWait).map(|n| {
                    buf.truncate(n);
                    buf
                }))
            }
            // The session asks for nothing else.
            _ => PortResult::Read(Err(LinkError::Unsupported)),
        };
        Input::Port(PortInput::Done(id, result))
    }

    fn wait_until(&mut self, at: Ticks) -> Input {
        let left = at.saturating_since(self.clock.now());
        if !left.is_zero() {
            self.pacer.pause(left);
        }
        Input::Port(PortInput::Timer)
    }

    fn event(&mut self, event: &Event) {
        // A job's end, once heard, is not forgotten for a later "idle": the
        // recovery of an earlier call that unwound ends the job first.
        let ended = matches!(self.answer, Some(Event::Stepped(Step::Finished(_))));
        if !(ended && matches!(event, Event::Stepped(Step::Idle))) || flawed!(end_overwritten) {
            self.answer = Some(event.clone());
        }
    }
}

impl<D, L, C, P, V> Session<D, L, C, P, V>
where
    D: StreamDialect,
    L: ByteLink,
    C: MonoClock,
    P: Pacer,
    V: ValidatorFactory,
{
    /// Takes every collaborator and sends the dialect's connect bytes.
    #[allow(clippy::too_many_arguments)] // each one is an injected dependency
    pub fn new(
        dialect: D,
        link: L,
        identity: DeviceIdentity,
        clock: C,
        pacer: P,
        gate: V,
        config: SessionConfig,
    ) -> Result<Self, DeviceError> {
        let mut session = Self::unconnected(dialect, link, identity, clock, pacer, gate, config);
        session.connect().map(|()| session)
    }

    /// A session over state saved as in doubt: it starts latched, and sends
    /// nothing, not even the connect bytes, until
    /// [`acknowledge_in_doubt`](PrintDevice::acknowledge_in_doubt). They then
    /// go ahead of the next `start` or `status`.
    #[allow(clippy::too_many_arguments)] // each one is an injected dependency
    pub fn new_in_doubt(
        dialect: D,
        link: L,
        identity: DeviceIdentity,
        clock: C,
        pacer: P,
        gate: V,
        config: SessionConfig,
    ) -> Self {
        let mut session = Self::unconnected(dialect, link, identity, clock, pacer, gate, config);
        session.core.assume_in_doubt();
        session
    }

    #[allow(clippy::too_many_arguments)]
    fn unconnected(
        dialect: D,
        link: L,
        identity: DeviceIdentity,
        clock: C,
        pacer: P,
        gate: V,
        config: SessionConfig,
    ) -> Self {
        let core = SessionCore::new(dialect, link.properties(), identity, gate, config);
        Session {
            core,
            link,
            clock,
            pacer,
            out: Outbox::new(),
            config,
            connected: false,
        }
    }

    /// Sends the connect bytes, if that is still owed.
    fn connect(&mut self) -> Result<(), DeviceError> {
        if self.connected {
            return Ok(());
        }
        match self.call(Command::Connect, None) {
            Some(Event::Connected(result)) => result.map(|()| self.connected = true),
            _ => Err(DeviceError::Timeout),
        }
    }

    /// Connects before a job. A printer that may still be printing is
    /// listened to first; unless it is heard to stop, the job is refused, so
    /// that no job byte ever goes ahead of the connect bytes.
    fn connect_for_start(&mut self) -> Result<(), FailureKind> {
        if self.connected || self.core.needs_acknowledgement() {
            return Ok(());
        }
        if self.core.may_be_printing() && !flawed!(connect_skipped_when_printing) {
            // What it says in answer matters less than whether it stopped.
            let _ = self.call(Command::Status, None);
            if self.core.may_be_printing() {
                return Err(FailureKind::NotReady);
            }
        }
        self.connect_if_free().map_err(|_| FailureKind::Unreachable)
    }

    /// Connects before a command, unless the core would refuse the command
    /// anyway: then it says why.
    fn connect_if_free(&mut self) -> Result<(), DeviceError> {
        match self.core.needs_acknowledgement() || self.core.may_be_printing() {
            true => Ok(()),
            false => self.connect(),
        }
    }

    /// Sends one command and runs the machine until it has nothing to ask.
    /// `None` if the bound on the work ran out first.
    fn call<'a>(
        &'a mut self,
        command: Command,
        job: Option<&'a mut (dyn DeviceJob + '_)>,
    ) -> Option<Event> {
        // Far more than any one command needs: its own waits are bounded by
        // polls, and each poll is at most a read and a pause.
        let polls = u64::from(self.config.max_polls)
            .saturating_mul(u64::from(self.config.status_attempts.max(1)))
            .saturating_mul(32)
            .saturating_add(10_000);
        let budget = usize::try_from(polls).unwrap_or(usize::MAX);
        let mut lent = Lent {
            core: &mut self.core,
            job,
        };
        let mut host = Host {
            link: &mut self.link,
            clock: &self.clock,
            pacer: &mut self.pacer,
            answer: None,
        };
        let wanted = kind(&command);
        let mut first = Some(Input::Command(command));
        // One step at a time: a clock that has stopped leaves a wake-up that
        // never comes due, so "nothing left to do" may never be said. The
        // answer is what ends the call.
        for _ in 0..budget {
            let end = run_blocking(&mut lent, &mut host, &mut self.out, &mut first, 1);
            let answered = first.is_none() && host.answer.as_ref().map(answer_kind) == Some(wanted);
            if answered || end == End::Idle {
                break;
            }
        }
        // Nothing queued outlives the call.
        self.out.take_effects();
        self.out.take_wake();
        host.answer.filter(|answer| answer_kind(answer) == wanted)
    }

    pub fn last_job(&self) -> Option<&JobDetail> {
        self.core.last_job()
    }

    /// The link underneath, for inspection.
    pub fn link(&self) -> &L {
        &self.link
    }

    #[cfg(test)]
    pub(crate) fn core_mut(&mut self) -> &mut SessionCore<D, V> {
        &mut self.core
    }

    /// The defects' tests reach into the printer between steps.
    #[cfg(test)]
    pub(crate) fn link_mut(&mut self) -> &mut L {
        &mut self.link
    }

    pub fn close(&mut self) -> Result<(), LinkError> {
        self.link.close()
    }

    /// See [`SessionCore::assume_in_doubt`]. A session made with
    /// [`new`](Self::new) has already sent its connect bytes: where the
    /// dialect has any, use [`new_in_doubt`](Self::new_in_doubt).
    pub fn assume_in_doubt(&mut self) {
        self.core.assume_in_doubt();
    }

    /// Whether the printer may still be printing something we gave up on.
    pub fn may_be_printing(&self) -> bool {
        self.core.may_be_printing()
    }

    /// See [`SessionCore::assume_printing`].
    pub fn assume_printing(&mut self) {
        self.core.assume_printing();
    }
}

impl<D, L, C, P, V> PrintDevice for Session<D, L, C, P, V>
where
    D: StreamDialect,
    L: ByteLink,
    C: MonoClock,
    P: Pacer,
    V: ValidatorFactory,
{
    fn identity(&self) -> &DeviceIdentity {
        self.core.identity()
    }

    fn capabilities(&self) -> &PrinterCapabilities {
        self.core.capabilities()
    }

    fn status(&mut self, _wait: Wait) -> Result<PrinterStatus, DeviceError> {
        self.connect_if_free()?;
        match self.call(Command::Status, None) {
            Some(Event::Status(result)) => result,
            _ => {
                self.core.abandon();
                Err(DeviceError::Timeout)
            }
        }
    }

    fn start(
        &mut self,
        job: &mut dyn DeviceJob,
        ticket: &JobTicket,
        limit: Wait,
    ) -> Result<(), StartError> {
        if let Err(kind) = self.connect_for_start() {
            return Err(Failure::before_effect(kind, None));
        }
        let command = Command::Start {
            ticket: ticket.clone(),
            limit,
        };
        match self.call(command, Some(job)) {
            Some(Event::Started(result)) => result,
            _ => {
                self.core.abandon();
                Err(Failure::before_effect(FailureKind::DeadlinePassed, None))
            }
        }
    }

    fn step(&mut self, job: &mut dyn DeviceJob, _wait: Wait) -> Step {
        match self.call(Command::Step, Some(job)) {
            Some(Event::Stepped(step)) => step,
            _ => self.core.abandon().map_or(Step::Idle, Step::Finished),
        }
    }

    fn drain_events(&mut self, out: &mut dyn FnMut(DeviceSignal)) {
        self.core.drain_events(out);
    }

    /// Byte-stream printers keep no job history.
    fn reconcile(&mut self, _tag: &JobTag, _wait: Wait) -> Result<Reconcile, DeviceError> {
        Ok(Reconcile::Unknown)
    }

    fn cancel(&mut self) -> Result<CancelOutcome, DeviceError> {
        Ok(self.core.cancel())
    }

    fn needs_acknowledgement(&self) -> bool {
        self.core.needs_acknowledgement()
    }

    fn acknowledge_in_doubt(&mut self) {
        self.core.acknowledge_in_doubt();
    }
}
