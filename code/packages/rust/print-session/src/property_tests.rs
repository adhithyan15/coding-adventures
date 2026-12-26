//! The numbered properties of spec PRN05, each with the one defect that
//! falsifies it.

// A refused start carries the printer's status, as in the library.
#![allow(clippy::result_large_err)]

use std::boxed::Box;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::vec;
use std::vec::Vec;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use command_stream::validate::ValidationError;
use device_link::fake::{LinkEffect, LinkOp, MemoryLink};
use device_link::{ByteLink, Direction, LinkError, LinkProperties, Progress, WriteError};
use effect_machine::{EffectId, Outbox};
use host_ports::effect::{PortCall, PortInput, PortRequest, PortResult};
use mono_clock::{MonoClock, Pacer, SimClock, Ticks, Wait};
use print_media::{Hmm, Media, MediaForm, MediaLength, MediaRequest, MediaShape};
use printer_dialect::testing::toy::*;
use printer_dialect::*;
use printer_model::testing::ScriptedJob;
use printer_model::*;

use crate::{Command, Event, Input, Lapse, Session, SessionConfig, SessionCore};

use crate::flaws::{with_flaws, Flaws};
use crate::toy_printer::{identity, job, status_model, Page, Query, ToyPrinter};

// ---- harness --------------------------------------------------------------

fn check<T>(cases: usize, gen: fn(&mut SplitMix64) -> T, prop: fn(&T) -> bool) -> Verdict
where
    T: std::fmt::Debug + Clone + 'static + std::panic::RefUnwindSafe,
{
    let options = PbtOptions {
        num_tests: cases,
        max_retries: 100,
        max_shrink_steps: 10,
        is_ci: true,
    };
    check_property(
        0x0D10_0005,
        &options,
        |rng| Ok(gen(rng)),
        prop,
        |v, _| (v, 0),
    )
}

/// The property holds for the code as built, and is falsified once the one
/// named defect is switched on.
fn holds_and_kills<T>(gen: fn(&mut SplitMix64) -> T, prop: fn(&T) -> bool, defect: Flaws)
where
    T: std::fmt::Debug + Clone + 'static + std::panic::RefUnwindSafe,
{
    let sound = check(40, gen, prop);
    assert!(matches!(sound, Verdict::Pass), "{sound:?}");
    let killed = with_flaws(defect, || check(40, gen, prop));
    assert!(!matches!(killed, Verdict::Pass), "the defect survived");
}

fn on(set: fn(&mut Flaws)) -> Flaws {
    let mut flaws = Flaws::default();
    set(&mut flaws);
    flaws
}

fn small(rng: &mut SplitMix64) -> u32 {
    rng.bounded(3) as u32
}

fn config() -> SessionConfig {
    SessionConfig {
        chunk_bytes: 512,
        max_polls: 60,
        ..SessionConfig::default()
    }
}

fn printer(clock: &SimClock, completion: Completion) -> ToyPrinter {
    ToyPrinter::new(clock, Direction::Bidirectional, completion)
}

type Toy<D = ToyDialect, V = ToyGate, C = SimClock> = Session<D, ToyPrinter, C, C, V>;

fn session(clock: &SimClock, printer: ToyPrinter) -> Toy {
    let dialect = ToyDialect::new(status_model(printer.completion));
    build(clock.clone(), dialect, ToyGate, printer)
}

fn build<D: StreamDialect, V: ValidatorFactory, C: MonoClock + Pacer + Clone>(
    clock: C,
    dialect: D,
    gate: V,
    printer: ToyPrinter,
) -> Toy<D, V, C> {
    Session::new(
        dialect,
        printer,
        identity(),
        clock.clone(),
        clock,
        gate,
        config(),
    )
    .unwrap()
}

/// Starts and steps a job; `None` if it does not end.
fn run(
    s: &mut dyn PrintDevice,
    pages: u32,
    ticket: &JobTicket,
) -> Result<Option<JobOutcome>, StartError> {
    let mut job = job(pages);
    s.start(&mut job, ticket, Wait::NoWait)?;
    for _ in 0..600 {
        if let Step::Finished(outcome) = s.step(&mut job, Wait::NoWait) {
            return Ok(Some(outcome));
        }
    }
    Ok(None)
}

fn plain() -> JobTicket {
    JobTicket::default()
}

/// Job rows the printer was sent.
fn job_bytes_sent(printer: &ToyPrinter) -> bool {
    printer.job_started
}

fn doubt(got: &Result<Option<JobOutcome>, StartError>) -> bool {
    matches!(got, Ok(Some(JobOutcome::InDoubt(_))))
}

/// A write fault at the given job write (the query is write 0).
fn write_fault(clock: &SimClock, at: u32, effect: LinkEffect) -> ToyPrinter {
    let mut p = printer(clock, Completion::Reported);
    let mut plan = fault_plan::FaultPlan::new();
    plan.queue_after(LinkOp::Write, 1 + at, effect);
    p.link = MemoryLink::new(clock.clone(), p.link.properties(), plan);
    p
}

// ---- PS-P1 to PS-P8: the line at the first byte ---------------------------

#[test]
fn ps_p1_nothing_is_written_after_a_failed_write() {
    fn prop(&at: &u32) -> bool {
        let clock = SimClock::new();
        let mut s = session(&clock, write_fault(&clock, at, LinkEffect::Timeout));
        let got = run(&mut s, 2, &plain());
        let trace = s.link().link.faults().trace();
        let failed = trace.iter().position(|t| t.injected);
        failed.is_some_and(|i| trace[i + 1..].iter().all(|t| t.op != LinkOp::Write)) && doubt(&got)
    }
    holds_and_kills(small, prop, on(|f| f.failed_write_repeated = true));
}

#[test]
fn ps_p2_a_refused_start_sends_no_job_byte() {
    fn prop(&bits: &u8) -> bool {
        let clock = SimClock::new();
        let mut p = printer(&clock, Completion::Reported);
        p.queries.push_back(Query::Errors(bits));
        let mut s = session(&clock, p);
        let got = run(&mut s, 1, &plain());
        got.is_err() && !job_bytes_sent(s.link())
    }
    holds_and_kills(
        |rng| [COVER_OPEN, MEDIA_OUT, MEDIA_JAM][rng.bounded(3) as usize],
        prop,
        on(|f| f.readiness_unchecked = true),
    );
}

#[test]
fn ps_p3_accepted_bytes_are_not_proof() {
    fn prop(&(pages, idle): &(u32, bool)) -> bool {
        let clock = SimClock::new();
        let completion = match idle {
            true => Completion::InferredFromIdle,
            false => Completion::None,
        };
        let mut s = session(&clock, printer(&clock, completion));
        run(&mut s, pages, &plain()) == Ok(Some(JobOutcome::Sent))
    }
    let gen: fn(&mut SplitMix64) -> (u32, bool) = |rng| (1 + small(rng), rng.bounded(2) == 0);
    holds_and_kills(gen, prop, on(|f| f.accepted_is_printed = true));
}

/// Seeing only idleness is not a report.
#[test]
fn ps_p13_inferred_completion_is_at_best_sent() {
    fn prop(&pages: &u32) -> bool {
        let clock = SimClock::new();
        let mut s = session(&clock, printer(&clock, Completion::InferredFromIdle));
        run(&mut s, pages, &plain()) == Ok(Some(JobOutcome::Sent))
    }
    holds_and_kills(
        |rng| 1 + small(rng),
        prop,
        on(|f| f.inferred_taken_as_report = true),
    );
}

#[test]
fn ps_p4_a_link_failure_after_the_first_byte_is_in_doubt() {
    fn prop(&at: &u32) -> bool {
        let clock = SimClock::new();
        let effect = LinkEffect::Disconnect { after: 0 };
        let mut s = session(&clock, write_fault(&clock, at, effect));
        doubt(&run(&mut s, 2, &plain())) && s.needs_acknowledgement()
    }
    holds_and_kills(small, prop, on(|f| f.failure_after_bytes_is_clean = true));
}

#[test]
fn ps_p5_in_doubt_means_no_io_until_a_person_answers() {
    fn prop(&at: &u32) -> bool {
        let clock = SimClock::new();
        let mut s = session(&clock, write_fault(&clock, at, LinkEffect::Timeout));
        if !doubt(&run(&mut s, 2, &plain())) {
            return false;
        }
        let wire = s.link().link.written().len();
        let again = run(&mut s, 1, &plain());
        let status = s.status(Wait::NoWait);
        let silent = s.link().link.written().len() == wire;
        silent
            && status == Err(DeviceError::Busy)
            && again.is_err_and(|e| e.kind == FailureKind::PreviousJobInDoubt)
    }
    holds_and_kills(small, prop, on(|f| f.latch_ignored = true));
}

/// A clock that never moves.
#[derive(Clone, Copy)]
struct Stopped;

impl MonoClock for Stopped {
    fn now(&self) -> Ticks {
        Ticks(0)
    }
}

impl Pacer for Stopped {
    fn pause(&mut self, _for: core::time::Duration) {}
}

#[test]
fn ps_p6_every_job_ends_though_the_clock_has_stopped() {
    fn prop(&pages: &u32) -> bool {
        let clock = SimClock::new();
        let mut p = printer(&clock, Completion::Reported);
        p.pages.push_back(Page::Silent);
        let dialect = ToyDialect::new(status_model(Completion::Reported));
        let mut s = build(Stopped, dialect, ToyGate, p);
        run(&mut s, pages, &plain()) == Ok(Some(JobOutcome::InDoubt(Doubt::NoCompletion)))
    }
    holds_and_kills(|rng| 1 + small(rng), prop, on(|f| f.polls_unbounded = true));
}

#[test]
fn ps_p7_no_query_is_written_while_a_job_runs() {
    fn prop(&pages: &u32) -> bool {
        let clock = SimClock::new();
        let mut p = printer(&clock, Completion::Reported);
        // Even a dialect that would allow it.
        let model = StatusModel {
            poll_busy: true,
            ..status_model(Completion::Reported)
        };
        p.completion = Completion::Reported;
        let mut s = build(clock.clone(), ToyDialect::new(model), ToyGate, p);
        let got = run(&mut s, pages, &plain());
        let wire = s.link().link.written();
        let queries = wire.windows(2).filter(|w| *w == &TOY_QUERY[..2]).count();
        got == Ok(Some(JobOutcome::Printed)) && queries == 1
    }
    holds_and_kills(
        |rng| 1 + small(rng),
        prop,
        on(|f| f.queries_while_printing = true),
    );
}

#[test]
fn ps_p8_a_write_only_link_never_yields_printed() {
    fn prop(&pages: &u32) -> bool {
        let clock = SimClock::new();
        let p = ToyPrinter::new(&clock, Direction::WriteOnly, Completion::Reported);
        let mut s = session(&clock, p);
        let ticket = JobTicket {
            media: MediaRequest::Size {
                width: Hmm(u32::from(TOY_WIDTH_MM) * 100),
                length: None,
            },
            ..plain()
        };
        run(&mut s, pages, &ticket) == Ok(Some(JobOutcome::Sent))
    }
    holds_and_kills(
        |rng| 1 + small(rng),
        prop,
        on(|f| f.direction_ignored = true),
    );
}

// ---- PS-P9, P14: what is not built fails closed ---------------------------

#[test]
fn ps_p9_a_hold_is_in_doubt_at_once() {
    fn prop(&at: &u32) -> bool {
        let clock = SimClock::new();
        let mut p = printer(&clock, Completion::Reported);
        p.pages.extend((0..at).map(|_| Page::Ok));
        p.pages.push_back(Page::Hold);
        let mut s = session(&clock, p);
        let got = run(&mut s, 3, &plain());
        got == Ok(Some(JobOutcome::InDoubt(Doubt::HeldByDevice))) && s.link().printed() == at
    }
    holds_and_kills(small, prop, on(|f| f.hold_ignored = true));
}

#[test]
fn ps_p14_a_streaming_model_is_still_awaited_page_by_page() {
    fn prop(&pages: &u32) -> bool {
        let clock = SimClock::new();
        let mut p = printer(&clock, Completion::Reported);
        p.pages.push_back(Page::Silent);
        let model = StatusModel {
            page_flow: PageFlow::Stream,
            ..status_model(Completion::Reported)
        };
        let mut s = build(clock.clone(), ToyDialect::new(model), ToyGate, p);
        let got = run(&mut s, pages, &plain());
        doubt(&got) && s.link().printed() == 1
    }
    holds_and_kills(
        |rng| 2 + small(rng),
        prop,
        on(|f| f.stream_pages_unawaited = true),
    );
}

// ---- PS-P10, P11, P15: lapsed, lost and stray effects ---------------------

#[derive(Clone, Copy, Debug)]
enum Kind {
    NotStarted,
    Silent,
    LateOk,
    Abandoned,
    Cancelled,
    CommandLost,
}

const KINDS: [Kind; 6] = [
    Kind::NotStarted,
    Kind::Silent,
    Kind::LateOk,
    Kind::Abandoned,
    Kind::Cancelled,
    Kind::CommandLost,
];

/// What the machine is told instead of the result of effect `id`.
fn instead(kind: Kind, id: EffectId, call: &PortCall) -> Input {
    Input::Lapsed(match kind {
        Kind::NotStarted => Lapse::NotStarted(id),
        Kind::Silent => Lapse::InDoubt { id, late: None },
        Kind::LateOk => Lapse::InDoubt {
            id,
            late: Some(match call {
                PortCall::Write { .. } => PortResult::Wrote(Ok(())),
                _ => PortResult::Read(Ok(vec![0x5A])),
            }),
        },
        Kind::Abandoned => Lapse::Abandoned(id),
        Kind::Cancelled => Lapse::Cancelled(id),
        Kind::CommandLost => Lapse::CommandLost,
    })
}

struct Driven {
    events: Vec<Event>,
    /// Effects asked for after the injected input was handled.
    after: usize,
    core: SessionCore<ToyDialect, ToyGate>,
}

/// Drives the machine by hand. The job's `at`-th effect (from 0) is answered
/// by `inject` instead of being performed.
fn drive(pages: u32, at: usize, inject: &dyn Fn(EffectId, &PortCall) -> Option<Input>) -> Driven {
    let clock = SimClock::new();
    let mut printer = printer(&clock, Completion::Reported);
    let dialect = ToyDialect::new(status_model(Completion::Reported));
    let mut core = SessionCore::new(
        dialect,
        printer.link.properties(),
        identity(),
        ToyGate,
        config(),
    );
    let mut job = job(pages);
    let mut out: Outbox<PortRequest, Event> = Outbox::new();
    let mut events = Vec::new();
    let mut input = Some(Input::Command(Command::Print {
        ticket: plain(),
        limit: Wait::NoWait,
    }));
    let (mut seen, mut after, mut injected, mut now) = (0, 0, false, Ticks(0));
    let mut started = false;
    for _ in 0..2_000 {
        if let Some(input) = input.take() {
            core.handle(input, now, Some(&mut job), &mut out);
        }
        for event in out.take_events() {
            started |= matches!(event, Event::Started(Ok(())));
            events.push(event);
        }
        if let Some((id, request)) = out.take_effects().pop() {
            after += usize::from(injected);
            let mine = started && !injected;
            let replaced = match mine && seen == at {
                true => inject(id, &request.call),
                false => None,
            };
            seen += usize::from(mine);
            injected |= replaced.is_some();
            input = replaced.or_else(|| {
                let result = match request.call {
                    PortCall::Write { bytes } => {
                        PortResult::Wrote(printer.write(&bytes, Wait::NoWait))
                    }
                    _ => {
                        let mut buf = vec![0; 512];
                        let read = printer.read(&mut buf, Wait::NoWait);
                        PortResult::Read(read.map(|n| buf[..n].to_vec()))
                    }
                };
                Some(Input::Port(PortInput::Done(id, result)))
            });
        } else if let Some(wake) = out.take_wake() {
            now = now.max(wake);
            input = Some(Input::Port(PortInput::Timer));
        } else {
            break;
        }
    }
    Driven {
        events,
        after,
        core,
    }
}

fn finished(events: &[Event]) -> Option<&JobOutcome> {
    events.iter().find_map(|e| match e {
        Event::Stepped(Step::Finished(outcome)) => Some(outcome),
        _ => None,
    })
}

/// Any lapse of a job's effect: in doubt, latched, and nothing more asked.
#[test]
fn ps_p10_a_lapsed_effect_leaves_the_job_in_doubt_and_latched() {
    fn prop(&(kind, at): &(usize, usize)) -> bool {
        let d = drive(2, at, &|id, call| Some(instead(KINDS[kind], id, call)));
        matches!(finished(&d.events), Some(JobOutcome::InDoubt(_)))
            && d.core.needs_acknowledgement()
            && d.after == 0
    }
    let gen: fn(&mut SplitMix64) -> (usize, usize) =
        |rng| (rng.bounded(6) as usize, rng.bounded(6) as usize);
    holds_and_kills(gen, prop, on(|f| f.lapses_ignored = true));
    // A write reported late is not believed, nor is a late reply.
    let late_write = on(|f| f.late_write_believed = true);
    let late_reply = on(|f| f.late_reply_believed = true);
    for defect in [late_write, late_reply] {
        let killed = with_flaws(defect, || check(60, gen, prop));
        assert!(!matches!(killed, Verdict::Pass));
    }
}

/// A waiting link returns at the deadline with nothing: that is no lapse of
/// anything, and the job goes on.
#[test]
fn an_empty_read_at_its_deadline_is_only_nothing_yet() {
    for timeout in [false, true] {
        let mut hit = 0;
        for at in 0..12 {
            let d = drive(2, at, &|id, call| {
                let late = match timeout {
                    true => Err(LinkError::Timeout),
                    false => Ok(Vec::new()),
                };
                matches!(call, PortCall::Read { .. }).then(|| {
                    Input::Lapsed(Lapse::InDoubt {
                        id,
                        late: Some(PortResult::Read(late)),
                    })
                })
            });
            assert_eq!(finished(&d.events), Some(&JobOutcome::Printed), "{at}");
            hit += u32::from(d.after > 0);
        }
        assert!(hit > 2, "{hit}");
    }
}

/// A late write that failed is taken at its word.
#[test]
fn a_late_failed_write_keeps_its_own_error() {
    let mut hit = 0;
    for at in 0..8 {
        let error = WriteError {
            error: LinkError::Timeout,
            progress: Progress::Exact(7),
        };
        let d = drive(2, at, &|id, call| {
            matches!(call, PortCall::Write { .. }).then(|| {
                Input::Lapsed(Lapse::InDoubt {
                    id,
                    late: Some(PortResult::Wrote(Err(error))),
                })
            })
        });
        if d.after > 0 || finished(&d.events) != Some(&JobOutcome::Printed) {
            let want = JobOutcome::InDoubt(Doubt::Write {
                error: LinkError::Timeout,
                progress: Progress::Exact(7),
            });
            assert_eq!(finished(&d.events), Some(&want), "{at}");
            hit += 1;
        }
    }
    assert!(hit > 2, "{hit}");
}

/// An unwound or cancelled step latches even with no job running, and a lapse
/// of an effect nobody waits for does nothing.
#[test]
fn ps_p11_a_torn_step_latches_and_a_stale_lapse_does_not() {
    fn prop(&kind: &usize) -> bool {
        let clock = SimClock::new();
        let printer = printer(&clock, Completion::Reported);
        let dialect = ToyDialect::new(status_model(Completion::Reported));
        let mut core = SessionCore::new(
            dialect,
            printer.link.properties(),
            identity(),
            ToyGate,
            config(),
        );
        let mut out = Outbox::new();
        let call = PortCall::Read { max: 1 };
        let input = instead(KINDS[kind], EffectId(99), &call);
        core.handle(input, Ticks(0), None, &mut out);
        let torn = matches!(
            KINDS[kind],
            Kind::Abandoned | Kind::Cancelled | Kind::CommandLost
        );
        core.needs_acknowledgement() == torn && out.take_events().is_empty()
    }
    holds_and_kills(
        |rng| rng.bounded(6) as usize,
        prop,
        on(|f| f.torn_step_forgotten = true),
    );
}

/// A link whose write unwinds once, in the middle of a job.
struct Bomb {
    printer: ToyPrinter,
    writes_left: u32,
}

impl ByteLink for Bomb {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
        if self.writes_left == 0 {
            self.writes_left = u32::MAX;
            std::panic::resume_unwind(Box::new("link"));
        }
        self.writes_left -= 1;
        self.printer.write(data, wait)
    }
    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        self.printer.read(buf, wait)
    }
    fn properties(&self) -> LinkProperties {
        self.printer.properties()
    }
    fn close(&mut self) -> Result<(), LinkError> {
        self.printer.close()
    }
}

/// A call that unwound and was caught: the next step ends the job in doubt,
/// and says so.
#[test]
fn ps_p12_an_unwound_write_is_reported_by_the_next_call() {
    fn prop(&at: &u32) -> bool {
        let clock = SimClock::new();
        let link = Bomb {
            printer: printer(&clock, Completion::Reported),
            writes_left: 1 + at,
        };
        let dialect = ToyDialect::new(status_model(Completion::Reported));
        let mut s = Session::new(
            dialect,
            link,
            identity(),
            clock.clone(),
            clock.clone(),
            ToyGate,
            config(),
        )
        .unwrap();
        let mut job = job(2);
        if s.start(&mut job, &plain(), Wait::NoWait).is_err() {
            return false;
        }
        for _ in 0..200 {
            let step = catch_unwind(AssertUnwindSafe(|| s.step(&mut job, Wait::NoWait)));
            if step.is_err() {
                let next = s.step(&mut job, Wait::NoWait);
                return matches!(next, Step::Finished(JobOutcome::InDoubt(_)))
                    && s.needs_acknowledgement();
            }
        }
        false
    }
    holds_and_kills(small, prop, on(|f| f.end_overwritten = true));
}

/// A result carrying another effect's id changes nothing.
#[test]
fn ps_p15_a_stray_result_is_ignored() {
    fn prop(&at: &usize) -> bool {
        let d = drive(2, at, &|id, _| {
            let stray = EffectId(id.0 + 1_000);
            let result = PortResult::Wrote(Err(WriteError::nothing_sent(LinkError::Closed)));
            Some(Input::Port(PortInput::Done(stray, result)))
        });
        // The real result never comes, so the job neither ends nor moves.
        finished(&d.events).is_none() && d.after == 0
    }
    holds_and_kills(
        |rng| rng.bounded(6) as usize,
        prop,
        on(|f| f.any_result_accepted = true),
    );
}

// ---- PS-P16 to P19: preflight and whose reply it is -----------------------

/// The toy dialect with another report of what is loaded.
struct Loads {
    inner: ToyDialect,
    loaded: Media,
    /// Offered besides the toy's roll.
    also: Option<ResolvedMedia>,
}

impl StreamDialect for Loads {
    type Frame = <ToyDialect as StreamDialect>::Frame;
    type Encoder = ToyEncoder;
    fn name(&self) -> &'static str {
        "loads"
    }
    fn completion_needs_busy(&self) -> bool {
        self.inner.completion_needs_busy()
    }
    fn capabilities(&self, id: &DeviceIdentity) -> PrinterCapabilities {
        let mut caps = self.inner.capabilities(id);
        if let Some(also) = &self.also {
            caps.media.supported.push(also.media.clone());
            caps.media.resolved.insert(0, also.clone());
        }
        caps
    }
    fn status_model(&self, id: &DeviceIdentity) -> StatusModel {
        self.inner.status_model(id)
    }
    fn connect_bytes(&self, _: &DeviceIdentity) -> &[u8] {
        &[]
    }
    fn status_request(
        &mut self,
        id: &DeviceIdentity,
        phase: JobPhase,
        out: &mut [u8],
    ) -> Option<usize> {
        self.inner.status_request(id, phase, out)
    }
    fn reset_framing(&mut self) {
        self.inner.reset_framing();
    }
    fn frame_status(&mut self, bytes: &[u8]) -> Framed<Self::Frame> {
        self.inner.frame_status(bytes)
    }
    fn interpret(&mut self, frame: &Self::Frame, phase: JobPhase) -> Report {
        let mut report = self.inner.interpret(frame, phase);
        report.status.loaded_media = Some(self.loaded.clone());
        report
    }
    fn begin_job(
        &mut self,
        header: &JobHeader<'_>,
        media: &ResolvedMedia,
        ticket: &JobTicket,
    ) -> Result<ToyEncoder, DialectError> {
        // The toy's encoder knows only its roll.
        let roll = self.inner.capabilities(&identity()).media.resolved[0].clone();
        let _ = media;
        self.inner.begin_job(header, &roll, ticket)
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

/// The widths the gate was told were loaded.
#[derive(Default)]
struct Watching(std::cell::RefCell<Vec<Option<u8>>>);

impl ValidatorFactory for &Watching {
    type Validator = <ToyGate as ValidatorFactory>::Validator;
    fn for_job(&self, expect: &Expectations) -> Result<Self::Validator, ValidationError> {
        self.0.borrow_mut().push(expect.loaded_width_mm);
        ToyGate.for_job(&Expectations {
            loaded_width_mm: None,
            ..*expect
        })
    }
}

fn roll() -> (Media, ResolvedMedia) {
    let caps = ToyDialect::default().capabilities(&identity());
    (
        caps.media.supported[0].clone(),
        caps.media.resolved[0].clone(),
    )
}

/// A piece cut to 30 mm, as wide as the roll.
fn die_cut() -> (Media, ResolvedMedia) {
    let (roll, mut resolved) = roll();
    let media = Media {
        length: MediaLength::Fixed(Hmm(3000)),
        form: MediaForm::DieCutRoll { gap: Hmm(300) },
        name: None,
        ..roll
    };
    let dots = Hmm(3000).to_px(resolved.dpi_y).unwrap();
    resolved.media = media.clone();
    resolved.printable_height_px = Some(dots);
    resolved.min_length_px = dots;
    resolved.max_length_px = dots;
    resolved.offset_y_px = 0;
    assert!(resolved.validate().is_ok());
    (media, resolved)
}

fn loaded_with(
    clock: &SimClock,
    loaded: Media,
    also: Option<ResolvedMedia>,
    request: MediaRequest,
) -> (
    Result<Option<JobOutcome>, StartError>,
    bool,
    Vec<Option<u8>>,
) {
    let watching = Watching::default();
    let dialect = Loads {
        inner: ToyDialect::default(),
        loaded,
        also,
    };
    let mut s = build(
        clock.clone(),
        dialect,
        &watching,
        printer(clock, Completion::Reported),
    );
    let ticket = JobTicket {
        media: request,
        ..plain()
    };
    let got = run(&mut s, 1, &ticket);
    let sent = s.link().job_started;
    (got, sent, watching.0.take())
}

/// A request for a roll is not met by a die-cut label, a round one, or a
/// sheet of the same width.
#[test]
fn ps_p16_the_loaded_piece_must_be_the_one_chosen() {
    fn prop(&which: &u8) -> bool {
        let clock = SimClock::new();
        let (rolled, _) = roll();
        let loaded = match which {
            0 => die_cut().0,
            1 => Media {
                shape: MediaShape::Ellipse,
                ..rolled.clone()
            },
            2 => Media {
                form: MediaForm::Sheet,
                ..die_cut().0
            },
            _ => Media {
                form: MediaForm::MarkedRoll,
                ..rolled.clone()
            },
        };
        let request = MediaRequest::Size {
            width: rolled.width,
            length: None,
        };
        let (got, sent, _) = loaded_with(&clock, loaded, None, request);
        got.is_err_and(|e| e.kind == FailureKind::WrongMedia) && !sent
    }
    holds_and_kills(
        |rng| rng.bounded(4) as u8,
        prop,
        on(|f| f.media_by_width_only = true),
    );
}

/// The gate can compare only a roll's width, so it is told of nothing else.
#[test]
fn ps_p17_a_cut_piece_is_not_shown_to_the_gate_as_a_roll() {
    fn prop(_: &u8) -> bool {
        let clock = SimClock::new();
        let (media, resolved) = die_cut();
        let (got, _, told) = loaded_with(&clock, media, Some(resolved), MediaRequest::Loaded);
        let roll_told = loaded_with(&clock, roll().0, None, MediaRequest::Loaded).2;
        got == Ok(Some(JobOutcome::Printed))
            && told.iter().all(Option::is_none)
            && roll_told.iter().all(|&w| w == Some(TOY_WIDTH_MM))
    }
    holds_and_kills(|_| 0, prop, on(|f| f.die_cut_is_a_roll = true));
}

/// A gate that wants one page more than the job has: only the dry run can see
/// that before a byte is sent.
struct Refusing;

impl ValidatorFactory for Refusing {
    type Validator = <ToyGate as ValidatorFactory>::Validator;
    fn for_job(&self, expect: &Expectations) -> Result<Self::Validator, ValidationError> {
        ToyGate.for_job(&Expectations {
            pages: expect.pages + 1,
            ..*expect
        })
    }
}

#[test]
fn ps_p18_a_job_the_gate_refuses_sends_no_byte() {
    fn prop(&pages: &u32) -> bool {
        let clock = SimClock::new();
        let p = printer(&clock, Completion::Reported);
        let mut s = build(clock.clone(), ToyDialect::default(), Refusing, p);
        let got = run(&mut s, pages, &plain());
        got.is_err() && !s.link().job_started
    }
    holds_and_kills(|rng| 1 + small(rng), prop, on(|f| f.dry_run_skipped = true));
}

#[test]
fn ps_p19_another_models_reply_is_refused() {
    fn prop(&pages: &u32) -> bool {
        let clock = SimClock::new();
        let mut p = printer(&clock, Completion::Reported);
        p.queries.push_back(Query::OtherModel);
        let mut s = session(&clock, p);
        let got = run(&mut s, pages, &plain());
        got.is_err_and(|e| e.kind == FailureKind::WrongModel) && !s.link().job_started
    }
    holds_and_kills(
        |rng| 1 + small(rng),
        prop,
        on(|f| f.other_model_accepted = true),
    );
}

/// "Completed" with no "printing" first is an earlier job's.
#[test]
fn ps_p20_a_stale_completion_confirms_nothing() {
    fn prop(_: &u8) -> bool {
        let clock = SimClock::new();
        let mut p = printer(&clock, Completion::Reported);
        p.pages.push_back(Page::Silent);
        let mut s = session(&clock, p);
        let mut job = job(1);
        if s.start(&mut job, &plain(), Wait::NoWait).is_err() {
            return false;
        }
        // The first step writes; the reply then waits to be read.
        s.step(&mut job, Wait::NoWait);
        let stale = toy_reply(TOY_MODEL, event::PAGE_DONE, 0, TOY_WIDTH_MM);
        s.link_mut().link.push_incoming(&stale);
        for _ in 0..300 {
            if let Step::Finished(outcome) = s.step(&mut job, Wait::NoWait) {
                return outcome == JobOutcome::InDoubt(Doubt::NoCompletion);
            }
        }
        false
    }
    holds_and_kills(|_| 0, prop, on(|f| f.stale_completion_counted = true));
}

/// A printer heard printing is not written to.
#[test]
fn ps_p21_a_printing_printer_is_only_listened_to() {
    fn prop(&pages: &u32) -> bool {
        let clock = SimClock::new();
        let mut p = printer(&clock, Completion::Reported);
        p.link
            .push_incoming(&toy_reply(TOY_MODEL, event::BUSY, 0, TOY_WIDTH_MM));
        let mut s = session(&clock, p);
        let got = run(&mut s, pages, &plain());
        got.is_err() && s.link().link.written().is_empty() && s.may_be_printing()
    }
    holds_and_kills(
        |rng| 1 + small(rng),
        prop,
        on(|f| f.busy_latch_ignored = true),
    );
}

/// A driver that gives up leaves the job in doubt, sent or not.
#[test]
fn ps_p22_an_abandoned_job_is_in_doubt_and_latched() {
    fn prop(&steps: &u32) -> bool {
        let clock = SimClock::new();
        let mut s = session(&clock, printer(&clock, Completion::Reported));
        let mut work = job(2);
        if s.start(&mut work, &plain(), Wait::NoWait).is_err() {
            return false;
        }
        for _ in 0..steps {
            s.step(&mut work, Wait::NoWait);
        }
        let outcome = s.core_mut().abandon();
        outcome == Some(JobOutcome::InDoubt(Doubt::Deadline))
            && s.needs_acknowledgement()
            && s.core_mut().abandon().is_none()
    }
    holds_and_kills(small, prop, on(|f| f.abandoned_unsent_is_clean = true));
}

// ---- PS-P23 to PS-P30: writes and words that belong to something else ------

/// The toy language with connect bytes, and an encoder that may leave a
/// page's end unmarked.
struct Odd {
    inner: ToyDialect,
    forget_end_of: Option<u32>,
}

struct Forgets {
    inner: ToyEncoder,
    page: Option<u32>,
}

impl JobEncoder for Forgets {
    fn next(&mut self, job: &mut dyn DeviceJob, out: &mut [u8]) -> Result<Emit, EncodeError> {
        Ok(match self.inner.next(job, out)? {
            Emit::Bytes {
                len,
                boundary: Boundary::PageEnd { page, .. },
            } if Some(page) == self.page => Emit::Bytes {
                len,
                boundary: Boundary::Command,
            },
            emit => emit,
        })
    }
}

impl StreamDialect for Odd {
    type Frame = <ToyDialect as StreamDialect>::Frame;
    type Encoder = Forgets;
    fn name(&self) -> &'static str {
        self.inner.name()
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
        b"HELLO"
    }
    fn status_request(
        &mut self,
        id: &DeviceIdentity,
        phase: JobPhase,
        out: &mut [u8],
    ) -> Option<usize> {
        self.inner.status_request(id, phase, out)
    }
    fn reset_framing(&mut self) {
        self.inner.reset_framing();
    }
    fn frame_status(&mut self, bytes: &[u8]) -> Framed<Self::Frame> {
        self.inner.frame_status(bytes)
    }
    fn interpret(&mut self, frame: &Self::Frame, phase: JobPhase) -> Report {
        self.inner.interpret(frame, phase)
    }
    fn begin_job(
        &mut self,
        header: &JobHeader<'_>,
        media: &ResolvedMedia,
        ticket: &JobTicket,
    ) -> Result<Forgets, DialectError> {
        Ok(Forgets {
            inner: self.inner.begin_job(header, media, ticket)?,
            page: self.forget_end_of,
        })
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

/// A shell over the core that performs one effect a turn.
struct Bench {
    core: SessionCore<Odd, ToyGate>,
    job: ScriptedJob,
    printer: ToyPrinter,
    clock: SimClock,
    out: Outbox<PortRequest, Event>,
    queued: Vec<Input>,
    wake: Option<Ticks>,
    events: Vec<Event>,
    writes: Vec<Vec<u8>>,
}

impl Bench {
    fn new(forget_end_of: Option<u32>, pages: u32) -> Self {
        let clock = SimClock::new();
        let printer = printer(&clock, Completion::Reported);
        let dialect = Odd {
            inner: ToyDialect::new(status_model(Completion::Reported)),
            forget_end_of,
        };
        let core = SessionCore::new(
            dialect,
            printer.link.properties(),
            identity(),
            ToyGate,
            config(),
        );
        Bench {
            core,
            job: job(pages),
            printer,
            clock,
            out: Outbox::new(),
            queued: Vec::new(),
            wake: None,
            events: Vec::new(),
            writes: Vec::new(),
        }
    }

    fn feed(&mut self, input: Input) {
        let now = self.clock.now();
        self.core
            .handle(input, now, Some(&mut self.job), &mut self.out);
        self.events.extend(self.out.take_events());
        for (id, request) in self.out.take_effects() {
            let result = match request.call {
                PortCall::Write { bytes } => {
                    self.writes.push(bytes.clone());
                    PortResult::Wrote(self.printer.write(&bytes, Wait::NoWait))
                }
                _ => {
                    let mut buf = vec![0; 512];
                    let read = self.printer.read(&mut buf, Wait::NoWait);
                    PortResult::Read(read.map(|n| buf[..n].to_vec()))
                }
            };
            self.queued.push(Input::Port(PortInput::Done(id, result)));
        }
        self.wake = self.out.take_wake().or(self.wake);
    }

    fn turn(&mut self) -> bool {
        if let Some(input) = self.queued.pop() {
            self.feed(input);
        } else if let Some(wake) = self.wake.take() {
            self.clock.advance(wake.saturating_since(self.clock.now()));
            self.feed(Input::Port(PortInput::Timer));
        } else {
            return false;
        }
        true
    }

    fn run(&mut self) {
        for _ in 0..2_000 {
            if !self.turn() {
                return;
            }
        }
    }

    /// Starts a self-driven print and takes it `turns` past its start.
    fn print_for(&mut self, turns: u32) {
        self.feed(Input::Command(Command::Print {
            ticket: plain(),
            limit: Wait::NoWait,
        }));
        while !self.events.contains(&Event::Started(Ok(()))) && self.turn() {}
        for _ in 0..turns {
            self.turn();
        }
    }

    fn ended(&self) -> Option<&JobOutcome> {
        finished(&self.events)
    }

    fn reply(&mut self, model: u8, event: u8) {
        let reply = toy_reply(model, event, 0, TOY_WIDTH_MM);
        self.printer.link.push_incoming(&reply);
    }
}

#[test]
fn ps_p23_no_connect_bytes_while_anything_is_at_stake() {
    fn prop(&(turns, at_stake): &(u32, u32)) -> bool {
        let mut b = Bench::new(None, 2);
        match at_stake {
            0 => b.print_for(turns),
            1 => b.core.assume_in_doubt(),
            _ => b.core.assume_printing(),
        }
        if at_stake == 0 && b.ended().is_some() {
            return true;
        }
        let written = b.writes.len();
        b.feed(Input::Command(Command::Connect));
        b.writes.len() == written
            && b.events.last() == Some(&Event::Connected(Err(DeviceError::Busy)))
    }
    holds_and_kills(
        |rng| (rng.bounded(6) as u32, rng.bounded(3) as u32),
        prop,
        on(|f| f.connect_while_held = true),
    );
}

#[test]
fn ps_p24_a_refused_start_leaves_the_running_job_alone() {
    fn prop(&turns: &u32) -> bool {
        let mut b = Bench::new(None, 2);
        b.print_for(turns);
        if b.ended().is_some() {
            return true;
        }
        b.feed(Input::Command(Command::Start {
            ticket: plain(),
            limit: Wait::NoWait,
        }));
        b.run();
        b.ended() == Some(&JobOutcome::Printed)
    }
    holds_and_kills(
        |rng| rng.bounded(6) as u32,
        prop,
        on(|f| f.refused_start_takes_over = true),
    );
}

#[test]
fn ps_p25_another_job_is_not_read_from() {
    fn prop(&turns: &u32) -> bool {
        let mut b = Bench::new(None, 2);
        b.print_for(turns);
        if b.ended().is_some() {
            return true;
        }
        b.job = ScriptedJob::new(JobTag::new("other-job").unwrap(), vec![]);
        let written = b.writes.len();
        b.run();
        b.writes.len() == written
            && b.ended() == Some(&JobOutcome::InDoubt(Doubt::JobSource))
            && b.core.needs_acknowledgement()
    }
    holds_and_kills(
        |rng| rng.bounded(6) as u32,
        prop,
        on(|f| f.other_job_accepted = true),
    );
}

#[test]
fn ps_p26_saved_doubt_keeps_a_new_session_quiet() {
    fn prop(&pages: &u32) -> bool {
        let mut b = Bench::new(None, 1 + pages);
        b.core.assume_in_doubt();
        b.feed(Input::Command(Command::Connect));
        b.print_for(0);
        b.run();
        b.writes.is_empty() && b.core.needs_acknowledgement()
    }
    holds_and_kills(small, prop, on(|f| f.persisted_doubt_dropped = true));
}

#[test]
fn ps_p27_each_page_has_to_be_heard_to_start() {
    fn prop(&event: &u8) -> bool {
        let mut b = Bench::new(None, 2);
        b.printer.pages.push_back(Page::Ok);
        b.printer.pages.push_back(Page::Silent);
        b.print_for(0);
        while b.printer.printed() < 2 && b.turn() {}
        // Page 1's report again, while page 2 is out.
        b.reply(TOY_MODEL, event);
        b.run();
        b.ended() == Some(&JobOutcome::InDoubt(Doubt::NoCompletion))
    }
    holds_and_kills(
        |rng| [event::PAGE_DONE, event::JOB_DONE][rng.bounded(2) as usize],
        prop,
        on(|f| f.busy_counts_for_every_page = true),
    );
}

#[test]
fn ps_p28_busy_before_the_first_byte_sends_nothing() {
    fn prop(&pages: &u32) -> bool {
        let mut b = Bench::new(None, 1 + pages);
        b.feed(Input::Command(Command::Start {
            ticket: plain(),
            limit: Wait::NoWait,
        }));
        b.run();
        let written = b.writes.len();
        b.reply(TOY_MODEL, event::BUSY);
        b.feed(Input::Command(Command::Step));
        b.run();
        b.writes.len() == written
            && matches!(b.ended(), Some(JobOutcome::Failed(f)) if !f.effect_started)
            && b.core.may_be_printing()
    }
    holds_and_kills(small, prop, on(|f| f.last_look_busy_ignored = true));
}

#[test]
fn ps_p29_a_page_never_marked_as_sent_is_not_printed() {
    fn prop(&pages: &u32) -> bool {
        let mut b = Bench::new(Some(pages), 1 + pages);
        b.print_for(0);
        b.run();
        b.ended() == Some(&JobOutcome::InDoubt(Doubt::NoCompletion))
    }
    holds_and_kills(small, prop, on(|f| f.missing_pages_are_printed = true));
}

#[test]
fn ps_p30_another_models_reply_mid_job_stops_it() {
    fn prop(&turns: &u32) -> bool {
        let mut b = Bench::new(None, 3);
        b.print_for(turns);
        if b.ended().is_some() {
            return true;
        }
        b.reply(TOY_MODEL + 1, event::CONTINUE);
        b.run();
        // In doubt, or refused outright if no job byte had gone.
        match b.ended() {
            Some(JobOutcome::InDoubt(_)) => b.core.needs_acknowledgement(),
            Some(JobOutcome::Failed(f)) => !f.effect_started,
            _ => false,
        }
    }
    holds_and_kills(
        |rng| rng.bounded(4) as u32,
        prop,
        on(|f| f.other_model_accepted = true),
    );
}

#[test]
fn ps_p31_no_job_byte_goes_ahead_of_the_connect_bytes() {
    fn prop(&pages: &u32) -> bool {
        let clock = SimClock::new();
        let mut printer = printer(&clock, Completion::Reported);
        printer
            .link
            .push_incoming(&toy_reply(TOY_MODEL, event::READY, 0, TOY_WIDTH_MM));
        let dialect = Odd {
            inner: ToyDialect::new(status_model(Completion::Reported)),
            forget_end_of: None,
        };
        let mut s = Session::new_in_doubt(
            dialect,
            printer,
            identity(),
            clock.clone(),
            clock,
            ToyGate,
            config(),
        );
        s.assume_printing();
        s.acknowledge_in_doubt();
        let _ = s.start(&mut job(1 + pages), &plain(), Wait::NoWait);
        let written = s.link().link.written();
        written.windows(5).any(|w| w == b"HELLO")
    }
    holds_and_kills(small, prop, on(|f| f.connect_skipped_when_printing = true));
}
