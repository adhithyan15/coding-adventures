//! Ways a job could be printed twice, or called printed when it was not:
//! writes outside a job's own turn, another job handed to a running one, and
//! replies that belong to something else.

mod toy_printer;

use std::collections::VecDeque;

use device_link::*;
use effect_machine::{Machine, Outbox};
use host_ports::effect::*;
use mono_clock::{MonoClock, SimClock, Wait};
use print_session::*;
use printer_dialect::testing::toy::*;
use printer_dialect::*;
use printer_model::testing::ScriptedJob;
use printer_model::*;
use toy_printer::ToyPrinter;

/// The toy language with connect bytes that would reset a printer, and an
/// encoder that may forget to mark where a page ends.
struct Wrapped {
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

const HELLO: &[u8] = b"HELLO-RESET";

impl StreamDialect for Wrapped {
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
        HELLO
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
        media: &print_media::ResolvedMedia,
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
        media: &print_media::ResolvedMedia,
        ticket: &JobTicket,
    ) -> Expectations {
        self.inner.expectations(header, media, ticket)
    }
}

type Core = SessionCore<Wrapped, ToyGate>;

/// A shell that performs one effect a turn on the toy printer.
struct Shell {
    core: Core,
    job: ScriptedJob,
    out: Outbox<PortRequest, Event>,
    printer: ToyPrinter,
    clock: SimClock,
    events: Vec<Event>,
    writes: Vec<Vec<u8>>,
    queued: VecDeque<Input>,
    wake: Option<mono_clock::Ticks>,
}

impl Shell {
    fn new(forget_end_of: Option<u32>, pages: u32) -> Self {
        let clock = SimClock::new();
        let printer = ToyPrinter::new(&clock, Direction::Bidirectional, Completion::Reported);
        let dialect = Wrapped {
            inner: ToyDialect::new(toy_printer::status_model(Completion::Reported)),
            forget_end_of,
        };
        let config = SessionConfig {
            chunk_bytes: 512,
            max_polls: 100,
            ..SessionConfig::default()
        };
        let core = SessionCore::new(
            dialect,
            printer.link.properties(),
            toy_printer::identity(),
            ToyGate,
            config,
        );
        Shell {
            core,
            job: toy_printer::job(pages),
            out: Outbox::new(),
            printer,
            clock,
            events: Vec::new(),
            writes: Vec::new(),
            queued: VecDeque::new(),
            wake: None,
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
                PortCall::Read { max } => {
                    let mut buf = vec![0; max];
                    let read = self.printer.read(&mut buf, Wait::NoWait);
                    PortResult::Read(read.map(|n| buf[..n].to_vec()))
                }
                _ => unreachable!("only bytes"),
            };
            self.queued
                .push_back(Input::Port(PortInput::Done(id, result)));
        }
        if let Some(wake) = self.out.take_wake() {
            self.wake = Some(wake);
        }
    }

    fn turn(&mut self) -> bool {
        if let Some(input) = self.queued.pop_front() {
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
        for _ in 0..5_000 {
            if !self.turn() {
                return;
            }
        }
    }

    /// Until a row chunk has gone and its result is taken in.
    fn print_until_sending(&mut self) {
        self.feed(print());
        while !self.writes.iter().any(|w| w.len() > 100) {
            assert!(self.turn());
        }
        while !self.queued.is_empty() {
            self.turn();
        }
    }

    fn hellos(&self) -> usize {
        self.writes.iter().filter(|w| *w == HELLO).count()
    }

    fn finished(&self) -> Vec<JobOutcome> {
        self.events
            .iter()
            .filter_map(|e| match e {
                Event::Stepped(Step::Finished(o)) => Some(o.clone()),
                _ => None,
            })
            .collect()
    }
}

fn print() -> Input {
    Input::Command(Command::Print {
        ticket: JobTicket::default(),
        limit: Wait::NoWait,
    })
}

const BUSY: Event = Event::Connected(Err(DeviceError::Busy));

#[test]
fn no_connect_while_a_job_runs() {
    let mut s = Shell::new(None, 2);
    s.print_until_sending();
    s.feed(Input::Command(Command::Connect));
    assert_eq!(s.events.last(), Some(&BUSY));
    s.run();
    assert_eq!(s.hellos(), 0);
    assert_eq!(s.finished(), [JobOutcome::Printed]);
}

#[test]
fn no_connect_while_latched() {
    let mut s = Shell::new(None, 2);
    s.printer.pages.push_back(toy_printer::Page::Hold);
    s.feed(print());
    s.run();
    assert!(s.core.needs_acknowledgement());
    s.feed(Input::Command(Command::Connect));
    assert_eq!(s.events.last(), Some(&BUSY));
    assert_eq!(s.hellos(), 0);
    s.core.acknowledge_in_doubt();
    s.feed(Input::Command(Command::Connect));
    s.run();
    assert_eq!(s.hellos(), 1);
}

#[test]
fn no_connect_while_it_may_be_printing() {
    let mut s = Shell::new(None, 1);
    s.core.assume_printing();
    s.feed(Input::Command(Command::Connect));
    assert_eq!(s.events, [BUSY]);
    assert!(s.writes.is_empty());
}

#[test]
fn a_refused_start_does_not_stall_a_printing_job() {
    let mut s = Shell::new(None, 2);
    s.print_until_sending();
    s.feed(Input::Command(Command::Start {
        ticket: JobTicket::default(),
        limit: Wait::NoWait,
    }));
    s.run();
    assert_eq!(s.finished(), [JobOutcome::Printed]);
}

fn other_job() -> ScriptedJob {
    ScriptedJob::new(
        JobTag::new("other-job").unwrap(),
        vec![toy_printer::page(99), toy_printer::page(100)],
    )
}

/// Another job handed to a running one: nothing more is written.
#[test]
fn a_running_job_takes_no_other_job() {
    for after in 0..12 {
        let mut s = Shell::new(None, 2);
        s.feed(print());
        while !s.events.contains(&Event::Started(Ok(()))) {
            assert!(s.turn());
        }
        for _ in 0..after {
            s.turn();
        }
        if !s.finished().is_empty() {
            continue;
        }
        s.job = other_job();
        let written = s.writes.len();
        s.run();
        assert_eq!(s.writes.len(), written, "{after}");
        assert_eq!(
            s.finished(),
            [JobOutcome::InDoubt(Doubt::JobSource)],
            "{after}"
        );
    }
}

#[test]
fn a_session_stepped_with_another_job_stops() {
    let clock = SimClock::new();
    let printer = ToyPrinter::new(&clock, Direction::Bidirectional, Completion::Reported);
    let mut s = toy_printer::session(printer, &clock);
    let mut a = toy_printer::job(2);
    s.start(&mut a, &JobTicket::default(), Wait::NoWait)
        .unwrap();
    s.step(&mut a, Wait::NoWait);
    let written = s.link().link.written().len();
    let mut b = other_job();
    assert_eq!(
        s.step(&mut b, Wait::NoWait),
        Step::Finished(JobOutcome::InDoubt(Doubt::JobSource))
    );
    assert_eq!(s.link().link.written().len(), written);
    assert!(s.needs_acknowledgement());
}

#[test]
fn a_machine_taken_apart_mid_job_does_not_print_another() {
    let mut s = Shell::new(None, 2);
    s.print_until_sending();
    let written = s.writes.len();
    let Shell {
        core, out, printer, ..
    } = s;
    drop((out, printer));
    let mut machine = SessionMachine::new(core, other_job());
    let mut out = Outbox::new();
    machine.handle(
        Input::Command(Command::Step),
        mono_clock::Ticks(0),
        &mut out,
    );
    assert!(written > 0 && out.take_effects().is_empty());
    assert!(machine.core().needs_acknowledgement());
}

#[test]
fn a_reply_from_another_model_during_a_job() {
    let mut s = Shell::new(None, 2);
    s.print_until_sending();
    s.printer
        .link
        .push_incoming(&toy_reply(TOY_MODEL + 1, event::CONTINUE, 0, TOY_WIDTH_MM));
    s.run();
    assert_eq!(s.finished(), [JobOutcome::InDoubt(Doubt::BadStatus)]);
}

#[test]
fn a_page_end_the_encoder_forgot_is_not_printed() {
    let mut s = Shell::new(Some(1), 2);
    s.feed(print());
    s.run();
    assert_eq!(s.finished(), [JobOutcome::InDoubt(Doubt::NoCompletion)]);
}

/// Page 1's "completed" heard again while page 2 is out says nothing of page 2.
#[test]
fn a_duplicate_from_the_last_page_is_not_this_pages() {
    let mut s = Shell::new(None, 2);
    s.printer.pages.push_back(toy_printer::Page::Ok);
    s.printer.pages.push_back(toy_printer::Page::Silent);
    s.feed(print());
    while s.printer.printed() < 2 {
        assert!(s.turn());
    }
    s.printer
        .link
        .push_incoming(&toy_reply(TOY_MODEL, event::PAGE_DONE, 0, TOY_WIDTH_MM));
    s.run();
    assert_eq!(s.finished(), [JobOutcome::InDoubt(Doubt::NoCompletion)]);
}

/// "Busy" heard just before the first byte: the printer is left alone.
#[test]
fn busy_before_the_first_byte_sends_nothing() {
    let mut s = Shell::new(None, 1);
    s.feed(Input::Command(Command::Start {
        ticket: JobTicket::default(),
        limit: Wait::NoWait,
    }));
    s.run();
    assert_eq!(s.events.last(), Some(&Event::Started(Ok(()))));
    let written = s.writes.len();
    s.printer
        .link
        .push_incoming(&toy_reply(TOY_MODEL, event::BUSY, 0, TOY_WIDTH_MM));
    s.feed(Input::Command(Command::Step));
    s.run();
    assert_eq!(s.writes.len(), written);
    assert!(matches!(
        s.finished().as_slice(),
        [JobOutcome::Failed(f)] if f.kind == FailureKind::NotReady && !f.effect_started
    ));
    assert!(!s.core.needs_acknowledgement() && s.core.may_be_printing());
}

/// State saved as in doubt: the new session does nothing until a person looked.
#[test]
fn a_session_over_saved_doubt_starts_latched() {
    let clock = SimClock::new();
    let printer = ToyPrinter::new(&clock, Direction::Bidirectional, Completion::Reported);
    let dialect = Wrapped {
        inner: ToyDialect::new(toy_printer::status_model(Completion::Reported)),
        forget_end_of: None,
    };
    let mut s = Session::new_in_doubt(
        dialect,
        printer,
        toy_printer::identity(),
        clock.clone(),
        clock.clone(),
        ToyGate,
        SessionConfig::default(),
    );
    let mut job = toy_printer::job(1);
    assert!(s.needs_acknowledgement());
    let refused = s
        .start(&mut job, &JobTicket::default(), Wait::NoWait)
        .unwrap_err();
    assert_eq!(refused.kind, FailureKind::PreviousJobInDoubt);
    assert_eq!(s.status(Wait::NoWait), Err(DeviceError::Busy));
    assert!(s.link().link.written().is_empty());

    s.acknowledge_in_doubt();
    // (The toy printer cannot read this test's connect bytes, so whether the
    // start then succeeds is not the point.)
    let _ = s.start(&mut job, &JobTicket::default(), Wait::NoWait);
    assert!(s.link().link.written().starts_with(HELLO));
}

#[test]
fn doubt_can_be_put_back_on_a_core() {
    let mut s = Shell::new(None, 1);
    s.core.assume_in_doubt();
    s.feed(Input::Command(Command::Connect));
    s.feed(print());
    s.run();
    assert!(s.writes.is_empty());
    assert!(s.core.needs_acknowledgement());
}

fn restored(printer: ToyPrinter, clock: &SimClock) -> Restored {
    let dialect = Wrapped {
        inner: ToyDialect::new(toy_printer::status_model(Completion::Reported)),
        forget_end_of: None,
    };
    Session::new_in_doubt(
        dialect,
        printer,
        toy_printer::identity(),
        clock.clone(),
        clock.clone(),
        ToyGate,
        SessionConfig::default(),
    )
}

type Restored = Session<Wrapped, ToyPrinter, SimClock, SimClock, ToyGate>;

/// Restored, and told the printer may be printing: the connect bytes are still
/// owed, and go only once it has been heard to stop.
#[test]
fn the_connect_bytes_are_not_skipped_after_listening() {
    let clock = SimClock::new();
    let mut printer = ToyPrinter::new(&clock, Direction::Bidirectional, Completion::Reported);
    printer
        .link
        .push_incoming(&toy_reply(TOY_MODEL, event::READY, 0, TOY_WIDTH_MM));
    let mut s = restored(printer, &clock);
    s.assume_printing();
    s.acknowledge_in_doubt();
    let _ = s.start(
        &mut toy_printer::job(1),
        &JobTicket::default(),
        Wait::NoWait,
    );
    let written = s.link().link.written();
    // Only a status query may go ahead of the connect bytes.
    assert!(written.windows(HELLO.len()).any(|w| w == HELLO));
}

#[test]
fn still_printing_refuses_the_start_and_sends_nothing() {
    let clock = SimClock::new();
    let printer = ToyPrinter::new(&clock, Direction::Bidirectional, Completion::Reported);
    let mut s = restored(printer, &clock);
    s.assume_printing();
    s.acknowledge_in_doubt();
    let refused = s
        .start(
            &mut toy_printer::job(1),
            &JobTicket::default(),
            Wait::NoWait,
        )
        .unwrap_err();
    assert_eq!(refused.kind, FailureKind::NotReady);
    assert!(s.link().link.written().is_empty());
}

#[test]
fn a_connect_that_fails_after_the_look_refuses_the_start() {
    let clock = SimClock::new();
    let mut printer = ToyPrinter::new(&clock, Direction::Bidirectional, Completion::Reported);
    printer.link.disconnect();
    let mut s = restored(printer, &clock);
    s.acknowledge_in_doubt();
    let refused = s
        .start(
            &mut toy_printer::job(1),
            &JobTicket::default(),
            Wait::NoWait,
        )
        .unwrap_err();
    assert_eq!(refused.kind, FailureKind::Unreachable);
    assert!(!refused.effect_started);
    assert!(s.status(Wait::NoWait).is_err());
}

#[test]
fn no_connect_after_another_models_reply() {
    let mut s = Shell::new(None, 1);
    s.printer.queries.push_back(toy_printer::Query::OtherModel);
    s.feed(Input::Command(Command::Status));
    s.run();
    assert!(!s.core.needs_acknowledgement() && !s.core.may_be_printing());
    let written = s.writes.len();
    s.feed(Input::Command(Command::Connect));
    assert_eq!(s.events.last(), Some(&BUSY));
    assert_eq!(s.writes.len(), written);
}

/// The toy printer behind a link that can be slow to say "ready", or can fail
/// the one write of the connect bytes.
struct Awkward {
    inner: ToyPrinter,
    clock: SimClock,
    /// "Ready" is put on the wire once the clock reaches this.
    ready_at: Option<mono_clock::Ticks>,
    connect_fails: bool,
}

impl ByteLink for Awkward {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
        if self.connect_fails && data == HELLO {
            return Err(WriteError {
                error: LinkError::Busy,
                progress: Progress::AtLeast(0),
            });
        }
        self.inner.write(data, wait)
    }
    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        if self.ready_at.is_some_and(|at| self.clock.now() >= at) {
            self.ready_at = None;
            let reply = toy_reply(TOY_MODEL, event::READY, 0, TOY_WIDTH_MM);
            self.inner.link.push_incoming(&reply);
        }
        self.inner.read(buf, wait)
    }
    fn properties(&self) -> LinkProperties {
        self.inner.link.properties()
    }
    fn close(&mut self) -> Result<(), LinkError> {
        Ok(())
    }
}

fn awkward(
    ready_after: Option<u64>,
    connect_fails: bool,
) -> Session<Wrapped, Awkward, SimClock, SimClock, ToyGate> {
    let clock = SimClock::new();
    let printer = ToyPrinter::new(&clock, Direction::Bidirectional, Completion::Reported);
    let link = Awkward {
        ready_at: ready_after.map(|ms| {
            clock
                .now()
                .saturating_add(std::time::Duration::from_millis(ms))
        }),
        inner: printer,
        clock: clock.clone(),
        connect_fails,
    };
    let dialect = Wrapped {
        inner: ToyDialect::new(toy_printer::status_model(Completion::Reported)),
        forget_end_of: None,
    };
    let config = SessionConfig {
        drain_quiet: std::time::Duration::from_millis(100),
        ..SessionConfig::default()
    };
    Session::new_in_doubt(
        dialect,
        link,
        toy_printer::identity(),
        clock.clone(),
        clock,
        ToyGate,
        config,
    )
}

/// The first listen gives up; "ready" comes a moment later. The start that
/// did not hear it is refused, rather than going on without connecting.
#[test]
fn ready_heard_too_late_refuses_the_start() {
    let mut s = awkward(Some(150), false);
    s.assume_printing();
    s.acknowledge_in_doubt();
    let refused = s
        .start(
            &mut toy_printer::job(1),
            &JobTicket::default(),
            Wait::NoWait,
        )
        .unwrap_err();
    assert_eq!(refused.kind, FailureKind::NotReady);
    assert!(!s.link().inner.job_started);
    assert!(s.link().inner.link.written().is_empty());
}

#[test]
fn a_failed_connect_write_refuses_the_start() {
    let mut s = awkward(None, true);
    s.acknowledge_in_doubt();
    let refused = s
        .start(
            &mut toy_printer::job(1),
            &JobTicket::default(),
            Wait::NoWait,
        )
        .unwrap_err();
    assert_eq!(refused.kind, FailureKind::Unreachable);
    assert!(!s.link().inner.job_started);
    assert!(s.link().inner.link.written().is_empty());
}

#[test]
fn status_listens_before_it_connects() {
    let mut s = awkward(Some(0), false);
    s.assume_printing();
    s.acknowledge_in_doubt();
    s.status(Wait::NoWait).unwrap();
    assert!(!s.may_be_printing());
    // Heard it stop by listening; no connect bytes went while it might print.
    let written = s.link().inner.link.written();
    assert!(!written.windows(HELLO.len()).any(|w| w == HELLO));
}
