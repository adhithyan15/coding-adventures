//! Parts that misbehave: a dialect, an encoder, a gate and a host that each do
//! one odd thing. The session refuses or ends in doubt, and never loops.

mod toy_printer;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use command_stream::validate::{JobSummary, JobValidator, RuleId, ValidationError};
use device_link::{ByteLink, Direction, LinkError, LinkProperties, WriteError};
use effect_machine::{EffectId, Lapsed, Machine, Outbox};
use host_ports::effect::{PortCall, PortInput, PortRequest, PortResult};
use mono_clock::{MonoClock, Pacer, SimClock, Ticks, Wait};
use print_media::ResolvedMedia;
use print_session::{
    Command, Event, Input, Lapse, Session, SessionConfig, SessionCore, SessionMachine,
};
use printer_dialect::testing::toy::*;
use printer_dialect::*;
use printer_model::*;
use toy_printer::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Quirk {
    #[default]
    None,
    /// A query longer than the buffer it was given.
    LongQuery,
    /// Bytes that are refused without being consumed.
    Stuck,
    /// Bytes consumed one at a time with nothing said about them.
    Silent,
    /// Never a whole frame.
    Never,
    /// An error in the status that the verdict does not mention.
    QuietError,
    /// Connect bytes to send.
    Hello,
    /// Always one more query to ask.
    Chatty,
}

/// How the second encoder (the one that writes) differs from the first.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Writer {
    #[default]
    Honest,
    Empty,
    Overlong,
    SourceFails,
}

struct Odd {
    inner: ToyDialect,
    quirk: Quirk,
    writer: Writer,
    jobs: u32,
}

struct OddEncoder {
    inner: ToyEncoder,
    writer: Writer,
}

impl JobEncoder for OddEncoder {
    fn next(&mut self, job: &mut dyn DeviceJob, out: &mut [u8]) -> Result<Emit, EncodeError> {
        let boundary = Boundary::Command;
        match self.writer {
            Writer::Honest => self.inner.next(job, out),
            Writer::Empty => Ok(Emit::Bytes { len: 0, boundary }),
            Writer::Overlong => Ok(Emit::Bytes {
                len: out.len() + 1,
                boundary,
            }),
            Writer::SourceFails => Err(EncodeError::Source(JobSourceError::Unavailable)),
        }
    }
}

impl StreamDialect for Odd {
    type Frame = <ToyDialect as StreamDialect>::Frame;
    type Encoder = OddEncoder;
    fn name(&self) -> &'static str {
        "odd"
    }
    fn completion_needs_busy(&self) -> bool {
        self.inner.completion_needs_busy()
    }
    fn capabilities(&self, id: &DeviceIdentity) -> PrinterCapabilities {
        self.inner.capabilities(id)
    }
    fn status_model(&self, id: &DeviceIdentity) -> StatusModel {
        self.inner.status_model(id)
    }
    fn connect_bytes(&self, _: &DeviceIdentity) -> &[u8] {
        match self.quirk {
            Quirk::Hello => &[0],
            _ => &[],
        }
    }
    fn status_request(
        &mut self,
        id: &DeviceIdentity,
        phase: JobPhase,
        out: &mut [u8],
    ) -> Option<usize> {
        if self.quirk == Quirk::Chatty {
            self.inner.reset_framing();
        }
        let len = self.inner.status_request(id, phase, out)?;
        match self.quirk {
            Quirk::LongQuery => Some(out.len() + 1),
            _ => Some(len),
        }
    }
    fn reset_framing(&mut self) {
        self.inner.reset_framing();
    }
    fn frame_status(&mut self, bytes: &[u8]) -> Framed<Self::Frame> {
        let consumed = match self.quirk {
            Quirk::Stuck => {
                return Framed {
                    consumed: 0,
                    frame: Some(Err(FrameError::Unrecognised)),
                }
            }
            Quirk::Silent => 1,
            Quirk::Never => 0,
            _ => return self.inner.frame_status(bytes),
        };
        Framed {
            consumed,
            frame: None,
        }
    }
    fn interpret(&mut self, frame: &Self::Frame, phase: JobPhase) -> Report {
        let mut report = self.inner.interpret(frame, phase);
        if self.quirk == Quirk::QuietError && !matches!(phase, JobPhase::Preflight) {
            report.verdict = Verdict::Continue;
            report.status.reasons.insert(Reason {
                kind: ReasonKind::Other,
                severity: Severity::Error,
            });
        }
        report
    }
    fn begin_job(
        &mut self,
        header: &JobHeader<'_>,
        media: &ResolvedMedia,
        ticket: &JobTicket,
    ) -> Result<OddEncoder, DialectError> {
        self.jobs += 1;
        let writer = match self.jobs % 2 {
            0 => self.writer,
            _ => Writer::Honest,
        };
        let inner = self.inner.begin_job(header, media, ticket)?;
        Ok(OddEncoder { inner, writer })
    }
    fn expectations(
        &self,
        header: &JobHeader<'_>,
        media: &ResolvedMedia,
        ticket: &JobTicket,
    ) -> Expectations {
        self.inner.expectations(header, media, ticket)
    }
}

/// What is wrong with the gate.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Gate {
    #[default]
    Sound,
    /// No validator for the writing pass.
    NoneToWrite,
    /// Counts one page too many in the dry run.
    Miscounts,
    /// Counts one raster line too many.
    MiscountsLines,
    /// Refuses the end of the job in the writing pass only.
    BadEnd,
    /// Refuses the first chunk of the writing pass.
    BadChunk,
}

#[derive(Default)]
struct OddGate(Gate, Cell<u32>);

struct OddValidator {
    inner: <ToyGate as ValidatorFactory>::Validator,
    gate: Gate,
    writing: bool,
}

fn refused() -> ValidationError {
    ValidationError {
        at: 0,
        command_index: 0,
        rule: RuleId("odd"),
        cause: None,
    }
}

impl JobValidator for OddValidator {
    fn push(&mut self, bytes: &[u8]) -> Result<(), ValidationError> {
        match self.writing && self.gate == Gate::BadChunk {
            true => Err(refused()),
            false => self.inner.push(bytes),
        }
    }
    fn finish(&mut self) -> Result<JobSummary, ValidationError> {
        let mut summary = self.inner.finish()?;
        if self.writing && self.gate == Gate::BadEnd {
            return Err(refused());
        }
        summary.pages += u32::from(self.gate == Gate::Miscounts);
        summary.raster_lines += u64::from(self.gate == Gate::MiscountsLines);
        Ok(summary)
    }
    fn reset(&mut self) {
        self.inner.reset();
    }
}

impl ValidatorFactory for OddGate {
    type Validator = OddValidator;
    fn for_job(&self, expect: &Expectations) -> Result<OddValidator, ValidationError> {
        self.1.set(self.1.get() + 1);
        let writing = self.1.get().is_multiple_of(2);
        if writing && self.0 == Gate::NoneToWrite {
            return Err(refused());
        }
        Ok(OddValidator {
            inner: ToyGate.for_job(expect)?,
            gate: self.0,
            writing,
        })
    }
}

/// The toy printer on a link whose reads take time and whose replies can be
/// pushed after a given number of writes.
struct Link {
    printer: ToyPrinter,
    clock: SimClock,
    read_takes: Duration,
    /// Sent on every read while set.
    flood: Vec<Vec<u8>>,
    turn: usize,
    after_writes: Vec<(u32, Vec<u8>)>,
    writes: u32,
    unplugged: Rc<Cell<bool>>,
    /// Once a page is out and the printer has said all it had: these bytes,
    /// or for `Some(None)` the cable comes out.
    tail: Option<Option<Vec<u8>>>,
}

impl Link {
    fn new(clock: &SimClock) -> Self {
        Link {
            printer: ToyPrinter::new(clock, Direction::Bidirectional, Completion::Reported),
            clock: clock.clone(),
            read_takes: Duration::ZERO,
            flood: Vec::new(),
            turn: 0,
            after_writes: Vec::new(),
            writes: 0,
            unplugged: Rc::default(),
            tail: None,
        }
    }
}

impl ByteLink for Link {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
        let result = self.printer.write(data, wait);
        for (at, bytes) in &self.after_writes {
            if *at == self.writes {
                self.printer.link.push_incoming(bytes);
            }
        }
        self.writes += 1;
        result
    }
    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        self.clock.clone().pause(self.read_takes);
        if self.unplugged.get() {
            return Err(LinkError::Disconnected);
        }
        if let Some(frame) = self.flood.get(self.turn % self.flood.len().max(1)) {
            self.turn += 1;
            buf[..frame.len()].copy_from_slice(frame);
            return Ok(frame.len());
        }
        let n = self.printer.read(buf, wait)?;
        if n > 0 || self.printer.printed() == 0 {
            return Ok(n);
        }
        match self.tail.take() {
            Some(Some(bytes)) => {
                buf[..bytes.len()].copy_from_slice(&bytes);
                Ok(bytes.len())
            }
            Some(None) => Err(LinkError::Disconnected),
            None => Ok(0),
        }
    }
    fn properties(&self) -> LinkProperties {
        self.printer.properties()
    }
    fn close(&mut self) -> Result<(), LinkError> {
        self.printer.close()
    }
}

fn config() -> SessionConfig {
    SessionConfig {
        chunk_bytes: 512,
        max_polls: 100,
        ..SessionConfig::default()
    }
}

fn odd(quirk: Quirk, writer: Writer) -> Odd {
    Odd {
        inner: ToyDialect::new(status_model(Completion::Reported)),
        quirk,
        writer,
        jobs: 0,
    }
}

type Under = Session<Odd, Link, SimClock, SimClock, OddGate>;

fn session(clock: &SimClock, link: Link, dialect: Odd, gate: Gate) -> Under {
    Session::new(
        dialect,
        link,
        identity(),
        clock.clone(),
        clock.clone(),
        OddGate(gate, Cell::new(0)),
        config(),
    )
    .unwrap()
}

fn plain(clock: &SimClock) -> Under {
    let dialect = odd(Quirk::None, Writer::Honest);
    session(clock, Link::new(clock), dialect, Gate::Sound)
}

fn frame(event: u8, errors: u8) -> Vec<u8> {
    toy_reply(TOY_MODEL, event, errors, TOY_WIDTH_MM).to_vec()
}

#[test]
fn a_dialect_that_misbehaves_is_refused_at_preflight() {
    for quirk in [Quirk::LongQuery, Quirk::Stuck, Quirk::Silent, Quirk::Never] {
        let clock = SimClock::new();
        let mut link = Link::new(&clock);
        // Enough to overflow the reply buffer of a dialect that keeps it all.
        if quirk == Quirk::Never {
            link.flood = vec![vec![0x33; 512]];
        } else {
            link.printer.link.push_incoming(&[0x33; 600]);
        }
        let mut s = session(&clock, link, odd(quirk, Writer::Honest), Gate::Sound);
        let got = run(&mut s, 1, 1);
        assert!(got.is_err(), "{quirk:?} {got:?}");
        assert!(!s.link().printer.job_started, "{quirk:?}");
    }
}

#[test]
fn an_error_only_in_the_status_still_ends_the_job() {
    let clock = SimClock::new();
    let dialect = odd(Quirk::QuietError, Writer::Honest);
    let mut s = session(&clock, Link::new(&clock), dialect, Gate::Sound);
    let got = run(&mut s, 2, 1).unwrap().unwrap();
    assert!(matches!(got, JobOutcome::Failed(ref f) if f.effect_started));
}

/// The writing encoder goes wrong where the rehearsal did not.
#[test]
fn an_encoder_that_changes_after_the_dry_run() {
    for (writer, kind) in [
        (Writer::Empty, "rejected"),
        (Writer::Overlong, "rejected"),
        (Writer::SourceFails, "source"),
    ] {
        let clock = SimClock::new();
        let dialect = odd(Quirk::None, writer);
        let mut s = session(&clock, Link::new(&clock), dialect, Gate::Sound);
        let got = run(&mut s, 1, 1).unwrap().unwrap();
        let JobOutcome::Failed(f) = got else {
            panic!("{writer:?} {got:?}");
        };
        assert!(!f.effect_started, "{writer:?}");
        assert_eq!(f.kind == FailureKind::JobSource, kind == "source");
        assert!(!s.link().printer.job_started);
    }
}

#[test]
fn a_gate_that_refuses() {
    for gate in [
        Gate::NoneToWrite,
        Gate::Miscounts,
        Gate::MiscountsLines,
        Gate::BadChunk,
    ] {
        let clock = SimClock::new();
        let dialect = odd(Quirk::None, Writer::Honest);
        let mut s = session(&clock, Link::new(&clock), dialect, gate);
        let got = run(&mut s, 1, 1);
        assert!(!s.link().printer.job_started, "{gate:?}");
        assert!(
            matches!(got, Err(_) | Ok(Some(JobOutcome::Failed(_)))),
            "{gate:?} {got:?}"
        );
    }
    // Refused at the very end: everything was sent, so nobody knows.
    let clock = SimClock::new();
    let dialect = odd(Quirk::None, Writer::Honest);
    let mut s = session(&clock, Link::new(&clock), dialect, Gate::BadEnd);
    assert_eq!(
        run(&mut s, 1, 1),
        Ok(Some(JobOutcome::InDoubt(Doubt::Encoder)))
    );
}

/// Cooling lengthens a wait only so often.
#[test]
fn endless_cooling_ends() {
    let clock = SimClock::new();
    let mut link = Link::new(&clock);
    link.printer.pages.push_back(Page::Silent);
    for n in 1..12 {
        link.after_writes.push((n, frame(event::EXTEND, COOLING)));
    }
    let mut s = session(&clock, link, odd(Quirk::None, Writer::Honest), Gate::Sound);
    let mut job = job(1);
    s.start(&mut job, &JobTicket::default(), Wait::NoWait)
        .unwrap();
    s.step(&mut job, Wait::NoWait);
    let mut ended = None;
    for _ in 0..3_000 {
        // The printer goes on saying it is cooling.
        if let Step::Finished(outcome) = s.step(&mut job, Wait::NoWait) {
            ended = Some(outcome);
            break;
        }
    }
    assert!(matches!(ended, Some(JobOutcome::InDoubt(_))), "{ended:?}");
}

/// A torrent of changing statuses is kept only to a bound.
#[test]
fn signals_are_bounded_and_the_drain_ends() {
    let clock = SimClock::new();
    let mut link = Link::new(&clock);
    link.read_takes = Duration::from_millis(18);
    link.flood = vec![frame(event::CONTINUE, 0), frame(event::CONTINUE, COOLING)];
    let mut s = session(&clock, link, odd(Quirk::None, Writer::Honest), Gate::Sound);
    for _ in 0..8 {
        s.status(Wait::NoWait).ok();
    }
    assert!(clock.now().0 >= 1_000_000, "{}", clock.now().0);
    let mut signals = 0;
    s.drain_events(&mut |_| signals += 1);
    assert_eq!(signals, 256);
}

/// Once every page is confirmed, what happens next changes nothing.
#[test]
fn after_the_last_confirmation_nothing_undoes_it() {
    for tail in [
        Some(frame(event::ERROR, COVER_OPEN)),
        Some(frame(event::PAGE_DONE, 0)),
        None,
    ] {
        let clock = SimClock::new();
        let mut link = Link::new(&clock);
        // The printer says "busy, page done" and then an error, or vanishes.
        link.printer.pages.push_back(Page::DropReady);
        link.tail = Some(tail.clone());
        let dialect = odd(Quirk::None, Writer::Honest);
        let mut s = session(&clock, link, dialect, Gate::Sound);
        let mut work = job(1);
        s.start(&mut work, &JobTicket::default(), Wait::NoWait)
            .unwrap();
        let mut got = None;
        for _ in 0..200 {
            if let Step::Finished(outcome) = s.step(&mut work, Wait::NoWait) {
                got = Some(outcome);
                break;
            }
        }
        // Except a second "completed", which may be a second print.
        let again = tail.as_ref().is_some_and(|t| t[2] == event::PAGE_DONE);
        let want = match again {
            true => JobOutcome::InDoubt(Doubt::BadStatus),
            false => JobOutcome::Printed,
        };
        assert_eq!(got, Some(want), "{tail:?}");
    }
}

#[test]
fn a_cable_pulled_before_the_first_byte_is_a_clean_failure() {
    let clock = SimClock::new();
    let link = Link::new(&clock);
    let unplugged = link.unplugged.clone();
    let mut s = session(&clock, link, odd(Quirk::None, Writer::Honest), Gate::Sound);
    let mut work = job(1);
    s.start(&mut work, &JobTicket::default(), Wait::NoWait)
        .unwrap();
    unplugged.set(true);
    let got = s.step(&mut work, Wait::NoWait);
    let Step::Finished(JobOutcome::Failed(f)) = got else {
        panic!("{got:?}");
    };
    assert_eq!(f.kind, FailureKind::Unreachable);
    assert!(!f.effect_started && !s.needs_acknowledgement());
}

/// The job's own time limit passing once every page is confirmed does not
/// put a printed job in doubt.
#[test]
fn a_limit_that_passes_after_the_last_report() {
    let clock = SimClock::new();
    let mut link = Link::new(&clock);
    link.printer.pages.push_back(Page::DropReady);
    link.read_takes = Duration::from_millis(10);
    let mut s = session(&clock, link, odd(Quirk::None, Writer::Honest), Gate::Sound);
    let mut work = job(1);
    let limit = Wait::Until(Ticks(clock.now().0 + 5_000_000));
    s.start(&mut work, &JobTicket::default(), limit).unwrap();
    let mut got = None;
    for _ in 0..200 {
        let mut confirmed = false;
        s.drain_events(&mut |e| confirmed |= matches!(e, DeviceSignal::PageDone { .. }));
        if confirmed {
            clock.clone().pause(Duration::from_secs(10));
        }
        if let Step::Finished(outcome) = s.step(&mut work, Wait::NoWait) {
            got = Some(outcome);
            break;
        }
    }
    assert_eq!(got, Some(JobOutcome::Printed));
}

// ---- the machine by hand --------------------------------------------------

type Core = SessionCore<Odd, OddGate>;
type Out = Outbox<PortRequest, Event>;

fn core(quirk: Quirk, direction: Direction) -> Core {
    let properties = ToyPrinter::new(&SimClock::new(), direction, Completion::Reported)
        .link
        .properties();
    SessionCore::new(
        odd(quirk, Writer::Honest),
        properties,
        identity(),
        OddGate::default(),
        config(),
    )
}

fn give(core: &mut Core, job: Option<&mut dyn DeviceJob>, input: Input, out: &mut Out) {
    core.handle(input, Ticks(0), job, out);
}

fn only(out: &mut Out) -> (EffectId, PortCall) {
    let mut all = out.take_effects();
    assert_eq!(all.len(), 1);
    let (id, request) = all.remove(0);
    (id, request.call)
}

fn start(ticket: JobTicket) -> Input {
    Input::Command(Command::Start {
        ticket,
        limit: Wait::NoWait,
    })
}

#[test]
fn connect_bytes_are_written_once_and_a_lapse_fails_them() {
    for lapse in [false, true] {
        let mut core = core(Quirk::Hello, Direction::Bidirectional);
        let mut out = Out::new();
        give(&mut core, None, Input::Command(Command::Connect), &mut out);
        let (id, call) = only(&mut out);
        assert!(matches!(call, PortCall::Write { .. }));
        // Busy until it is answered.
        give(&mut core, None, Input::Command(Command::Connect), &mut out);
        assert_eq!(
            out.take_events(),
            [Event::Connected(Err(DeviceError::Busy))]
        );
        let (input, want) = match lapse {
            true => (
                Input::Lapsed(Lapse::NotStarted(id)),
                Err(DeviceError::Timeout),
            ),
            false => (
                Input::Port(PortInput::Done(id, PortResult::Wrote(Ok(())))),
                Ok(()),
            ),
        };
        give(&mut core, None, input, &mut out);
        assert_eq!(out.take_events(), [Event::Connected(want)]);
        assert!(!core.needs_acknowledgement());
        assert!(out.take_effects().is_empty());
    }
}

#[test]
fn commands_out_of_turn_are_refused_or_ignored() {
    let mut core = core(Quirk::None, Direction::Bidirectional);
    let mut out = Out::new();
    let mut work = job(1);
    give(&mut core, None, start(JobTicket::default()), &mut out);
    let no_job = out.take_events();
    assert!(matches!(&no_job[..], [Event::Started(Err(f))] if f.kind == FailureKind::JobSource));
    let none = JobTicket {
        copies: 0,
        ..JobTicket::default()
    };
    give(&mut core, Some(&mut work), start(none), &mut out);
    assert!(matches!(&out.take_events()[..], [Event::Started(Err(_))]));

    // Asking: a step, a print and a second start change nothing.
    give(
        &mut core,
        Some(&mut work),
        start(JobTicket::default()),
        &mut out,
    );
    let (id, _) = only(&mut out);
    let print = Input::Command(Command::Print {
        ticket: JobTicket::default(),
        limit: Wait::NoWait,
    });
    give(
        &mut core,
        Some(&mut work),
        Input::Command(Command::Step),
        &mut out,
    );
    assert!(out.take_events().is_empty());
    for input in [start(JobTicket::default()), print] {
        give(&mut core, Some(&mut work), input, &mut out);
        let busy = out.take_events();
        assert!(matches!(&busy[..], [Event::Started(Err(f))] if f.kind == FailureKind::NotReady));
    }
    assert!(out.take_effects().is_empty());
    // A lapse of some other effect.
    let other = EffectId(id.0 + 7);
    give(
        &mut core,
        Some(&mut work),
        Input::Lapsed(Lapse::NotStarted(other)),
        &mut out,
    );
    assert!(out.take_events().is_empty());
    assert!(!core.needs_acknowledgement());
}

/// A lapse before there is a job fails the command and latches nothing.
#[test]
fn a_lapse_while_asking_fails_the_command() {
    for command in [Input::Command(Command::Status), start(JobTicket::default())] {
        let mut core = core(Quirk::None, Direction::Bidirectional);
        let mut out = Out::new();
        let mut work = job(1);
        give(&mut core, Some(&mut work), command, &mut out);
        let (id, _) = only(&mut out);
        let lapse = Input::Lapsed(Lapse::InDoubt { id, late: None });
        give(&mut core, Some(&mut work), lapse, &mut out);
        assert_eq!(out.take_events().len(), 1);
        assert!(!core.needs_acknowledgement());
        assert!(out.take_effects().is_empty());
    }
}

/// A host that lends no job to a running one ends it in doubt once a byte
/// has gone, and cleanly before.
#[test]
fn a_step_without_its_job() {
    let mut core = core(Quirk::None, Direction::WriteOnly);
    let mut out = Out::new();
    let mut work = job(1);
    let ticket = JobTicket {
        media: print_media::MediaRequest::Size {
            width: print_media::Hmm(u32::from(TOY_WIDTH_MM) * 100),
            length: None,
        },
        ..JobTicket::default()
    };
    give(&mut core, Some(&mut work), start(ticket), &mut out);
    assert_eq!(out.take_events(), [Event::Started(Ok(()))]);
    give(&mut core, None, Input::Command(Command::Step), &mut out);
    let ended = out.take_events();
    assert!(
        matches!(&ended[..], [Event::Stepped(Step::Finished(JobOutcome::Failed(f)))]
            if f.kind == FailureKind::JobSource && !f.effect_started),
        "{ended:?}"
    );
}

#[test]
fn the_session_says_who_it_is() {
    let clock = SimClock::new();
    let s = plain(&clock);
    assert_eq!(s.identity(), &identity());
    assert!(!s.capabilities().media.supported.is_empty());
}

/// Performs the machine's effects on a toy printer until `stop` says one is
/// the one wanted, which is returned unperformed.
fn until(
    core: &mut Core,
    printer: &mut ToyPrinter,
    work: &mut dyn DeviceJob,
    out: &mut Out,
    stop: &dyn Fn(&Core, &PortCall) -> bool,
) -> Option<(EffectId, PortCall)> {
    let mut now = Ticks(0);
    for _ in 0..2_000 {
        let input = if let Some((id, request)) = out.take_effects().pop() {
            if stop(core, &request.call) {
                return Some((id, request.call));
            }
            let result = match request.call {
                PortCall::Write { bytes } => PortResult::Wrote(printer.write(&bytes, Wait::NoWait)),
                _ => {
                    let mut buf = vec![0; 512];
                    let read = printer.read(&mut buf, Wait::NoWait);
                    PortResult::Read(read.map(|n| buf[..n].to_vec()))
                }
            };
            Input::Port(PortInput::Done(id, result))
        } else if let Some(wake) = out.take_wake() {
            now = now.max(wake);
            Input::Port(PortInput::Timer)
        } else {
            Input::Command(Command::Step)
        };
        core.handle(input, now, Some(&mut *work), out);
    }
    None
}

fn toy_printer() -> ToyPrinter {
    ToyPrinter::new(
        &SimClock::new(),
        Direction::Bidirectional,
        Completion::Reported,
    )
}

/// A write that failed, and then no word on why: the write is the doubt.
#[test]
fn a_lapse_while_hearing_why_a_write_failed() {
    let (mut core, mut printer) = (core(Quirk::None, Direction::Bidirectional), toy_printer());
    let (mut work, mut out) = (job(1), Out::new());
    give(
        &mut core,
        Some(&mut work),
        start(JobTicket::default()),
        &mut out,
    );
    let is_write =
        |_: &Core, c: &PortCall| matches!(c, PortCall::Write { bytes } if bytes.len() > 8);
    let (id, _) = until(&mut core, &mut printer, &mut work, &mut out, &is_write).unwrap();
    let error = WriteError::nothing_sent(LinkError::Busy);
    let input = Input::Port(PortInput::Done(id, PortResult::Wrote(Err(error))));
    give(&mut core, Some(&mut work), input, &mut out);
    let (id, call) = only(&mut out);
    assert!(matches!(call, PortCall::Read { .. }));
    give(
        &mut core,
        Some(&mut work),
        Input::Lapsed(Lapse::NotStarted(id)),
        &mut out,
    );
    let want = Doubt::Write {
        error: LinkError::Busy,
        progress: error.progress,
    };
    assert_eq!(
        out.take_events().last(),
        Some(&Event::Stepped(Step::Finished(JobOutcome::InDoubt(want))))
    );
}

#[test]
fn a_read_answered_as_a_write_is_a_failed_read() {
    let mut core = core(Quirk::None, Direction::Bidirectional);
    let mut out = Out::new();
    give(&mut core, None, Input::Command(Command::Status), &mut out);
    let mut now = Ticks(0);
    for _ in 0..200 {
        if let Some((id, _)) = out.take_effects().pop() {
            let input = Input::Port(PortInput::Done(id, PortResult::Wrote(Ok(()))));
            core.handle(input, now, None, &mut out);
        } else if let Some(wake) = out.take_wake() {
            now = wake;
            core.handle(Input::Port(PortInput::Timer), now, None, &mut out);
        }
    }
    let events = out.take_events();
    assert!(matches!(&events[..], [Event::Status(Err(_))]), "{events:?}");
    // A timer nobody asked for does nothing.
    give(&mut core, None, Input::Port(PortInput::Timer), &mut out);
    assert!(out.take_events().is_empty() && out.take_effects().is_empty());
}

#[test]
fn a_status_query_on_a_dead_link_says_so() {
    let clock = SimClock::new();
    let link = Link::new(&clock);
    let unplugged = link.unplugged.clone();
    let mut s = session(&clock, link, odd(Quirk::None, Writer::Honest), Gate::Sound);
    unplugged.set(true);
    assert_eq!(s.status(Wait::NoWait), Err(DeviceError::Disconnected));
}

/// A dialect with more to ask gets eight queries, and replies that came
/// together are used one a round.
#[test]
fn query_rounds_are_bounded() {
    let clock = SimClock::new();
    let mut link = Link::new(&clock);
    let two = [frame(event::CONTINUE, 0), frame(event::CONTINUE, COOLING)].concat();
    link.after_writes = vec![(0, two)];
    let mut s = session(
        &clock,
        link,
        odd(Quirk::Chatty, Writer::Honest),
        Gate::Sound,
    );
    assert!(s.status(Wait::NoWait).is_ok());
    assert_eq!(s.link().writes, 8);
}

#[test]
fn a_job_taken_away_during_the_query_is_refused() {
    let mut core = core(Quirk::None, Direction::Bidirectional);
    let (mut work, mut out) = (job(1), Out::new());
    give(
        &mut core,
        Some(&mut work),
        start(JobTicket::default()),
        &mut out,
    );
    let mut printer = toy_printer();
    let mut now = Ticks(0);
    for _ in 0..100 {
        if let Some((id, request)) = out.take_effects().pop() {
            let result = match request.call {
                PortCall::Write { bytes } => PortResult::Wrote(printer.write(&bytes, Wait::NoWait)),
                _ => {
                    let mut buf = vec![0; 512];
                    let read = printer.read(&mut buf, Wait::NoWait);
                    PortResult::Read(read.map(|n| buf[..n].to_vec()))
                }
            };
            core.handle(
                Input::Port(PortInput::Done(id, result)),
                now,
                None,
                &mut out,
            );
        } else if let Some(wake) = out.take_wake() {
            now = wake;
            core.handle(Input::Port(PortInput::Timer), now, None, &mut out);
        }
    }
    let events = out.take_events();
    assert!(
        matches!(&events[..], [Event::Started(Err(f))] if f.kind == FailureKind::JobSource),
        "{events:?}"
    );
}

#[test]
fn a_page_that_is_already_encoded_is_refused() {
    struct Encoded(JobTag);
    impl DeviceJob for Encoded {
        fn tag(&self) -> &JobTag {
            &self.0
        }
        fn page_count(&self) -> u32 {
            1
        }
        fn open_page(&mut self, _: u32) -> Result<PageData, JobSourceError> {
            Ok(PageData::Encoded {
                format: DocumentFormat::Pdf,
                bytes: Box::new(Nothing),
            })
        }
    }
    struct Nothing;
    impl ByteSource for Nothing {
        fn read(&mut self, _: &mut [u8]) -> Result<usize, JobSourceError> {
            Ok(0)
        }
    }
    let clock = SimClock::new();
    let mut s = plain(&clock);
    let mut work = Encoded(JobTag::new("encoded").unwrap());
    let e = s
        .start(&mut work, &JobTicket::default(), Wait::NoWait)
        .unwrap_err();
    assert_eq!(
        e.kind,
        FailureKind::Rejected(DialectRejection::UnsupportedInput)
    );
}

#[test]
fn every_lapse_becomes_an_input_and_the_machine_gives_back_its_parts() {
    type Whole = SessionMachine<Odd, OddGate, printer_model::testing::ScriptedJob>;
    let id = EffectId(3);
    let done = Input::Port(PortInput::Done(id, PortResult::Read(Ok(Vec::new()))));
    for (lapsed, want) in [
        (Lapsed::NotStarted { id }, Lapse::NotStarted(id)),
        (Lapsed::Abandoned { id }, Lapse::Abandoned(id)),
        (Lapsed::Cancelled { id }, Lapse::Cancelled(id)),
        (Lapsed::CommandLost, Lapse::CommandLost),
        (
            Lapsed::InDoubt {
                id,
                late: Some(Box::new(done)),
            },
            Lapse::InDoubt {
                id,
                late: Some(PortResult::Read(Ok(Vec::new()))),
            },
        ),
        (
            Lapsed::InDoubt {
                id,
                late: Some(Box::new(Input::Port(PortInput::Timer))),
            },
            Lapse::InDoubt { id, late: None },
        ),
    ] {
        assert_eq!(Whole::lapsed(lapsed), Input::Lapsed(want));
    }
    let machine = Whole::new(core(Quirk::None, Direction::WriteOnly), job(1));
    let (core, work) = machine.into_parts();
    assert!(!core.needs_acknowledgement());
    assert_eq!(work.page_count(), 1);
}

/// More "cooling" than may lengthen the wait, all at once.
#[test]
fn extensions_past_the_limit_are_ignored() {
    let clock = SimClock::new();
    let mut link = Link::new(&clock);
    link.printer.pages.push_back(Page::Silent);
    link.tail = Some(Some(frame(event::EXTEND, COOLING).repeat(9)));
    let mut s = session(&clock, link, odd(Quirk::None, Writer::Honest), Gate::Sound);
    assert_eq!(
        run_long(&mut s, 1),
        Some(JobOutcome::InDoubt(Doubt::NoCompletion))
    );
}

fn run_long(s: &mut Under, pages: u32) -> Option<JobOutcome> {
    let mut work = job(pages);
    s.start(&mut work, &JobTicket::default(), Wait::NoWait)
        .unwrap();
    (0..5_000).find_map(|_| match s.step(&mut work, Wait::NoWait) {
        Step::Finished(outcome) => Some(outcome),
        _ => None,
    })
}

/// A pause of nothing is not slept.
#[test]
fn a_zero_pause_still_prints() {
    let clock = SimClock::new();
    let mut s = Session::new(
        odd(Quirk::None, Writer::Honest),
        Link::new(&clock),
        identity(),
        clock.clone(),
        clock.clone(),
        OddGate::default(),
        SessionConfig {
            poll_pause: Duration::ZERO,
            ..config()
        },
    )
    .unwrap();
    assert_eq!(run(&mut s, 1, 1), Ok(Some(JobOutcome::Printed)));
}

/// A second "print" while a job runs does not take over the machine.
#[test]
fn print_while_a_job_runs_is_refused() {
    let mut core = core(Quirk::None, Direction::WriteOnly);
    let (mut work, mut out) = (job(1), Out::new());
    let ticket = JobTicket {
        media: print_media::MediaRequest::Size {
            width: print_media::Hmm(u32::from(TOY_WIDTH_MM) * 100),
            length: None,
        },
        ..JobTicket::default()
    };
    give(&mut core, Some(&mut work), start(ticket.clone()), &mut out);
    assert_eq!(out.take_events(), [Event::Started(Ok(()))]);
    let print = Input::Command(Command::Print {
        ticket,
        limit: Wait::NoWait,
    });
    give(&mut core, Some(&mut work), print, &mut out);
    let events = out.take_events();
    assert!(
        matches!(&events[..], [Event::Started(Err(f))] if f.kind == FailureKind::NotReady),
        "{events:?}"
    );
    assert_eq!(out.take_wake(), None);
}
