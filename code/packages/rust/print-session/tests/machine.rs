//! The session as a machine: fed by hand, and run on the six host ports.

mod common;

use common::*;
use device_link::{Connector, Direction, LinkError, Progress};
use effect_machine::{End, Machine, Outbox};
use host_ports::conformance;
use host_ports::effect::{run_blocking, PortCall, PortInput, PortRequest, PortResult, Ports};
use host_ports::fake::{FakeEntropy, FakeFacts, FakeHttp, FakeJournal, FakeSecrets, FakeWallClock};
use mono_clock::{SimClock, Ticks, Wait};
use print_session::{Command, Event, Input, SessionCore, SessionMachine};
use printer_model::testing::ScriptedJob;
use printer_model::*;

type Printing = SessionMachine<brother_ql_raster::Ql800, brother_ql_raster::QlGate, ScriptedJob>;
type Out = Outbox<PortRequest, Event>;

fn machine(direction: Direction) -> Printing {
    let core = SessionCore::new(
        brother_ql_raster::Ql800::new(brother_ql_raster::ModelLimits::QL_800),
        properties(direction),
        identity(),
        brother_ql_raster::QlGate {
            model: brother_ql_raster::ModelLimits::QL_800,
        },
        config(),
    );
    SessionMachine::new(core, job(1))
}

/// No printer to connect to: the tests set the link themselves.
struct Unplugged;
impl Connector for Unplugged {
    type Link = ScriptedQl;
    fn connect(&mut self, _wait: Wait) -> Result<ScriptedQl, device_link::ConnectError> {
        Err(device_link::ConnectError::NotFound)
    }
}

/// Performs a machine's effects on `link` until it asks for nothing more.
fn drive(m: &mut Printing, link: ScriptedQl, clock: &SimClock, first: Command) -> Vec<Event> {
    let mut connector = Unplugged;
    let mut http = FakeHttp::new(clock.clone(), Box::new(conformance::fake_server));
    let (mut secrets, mut journal) = (FakeSecrets::new(), FakeJournal::new());
    let wall = FakeWallClock::new(1_700_000_000);
    let (mut entropy, mut facts) = (FakeEntropy::new(), FakeFacts::default());
    let mut pacer = clock.clone();
    let mut ports = Ports {
        connector: &mut connector,
        http: &mut http,
        secrets: &mut secrets,
        journal: &mut journal,
        clock,
        pacer: &mut pacer,
        wall: &wall,
        entropy: &mut entropy,
        facts: &mut facts,
        link: Some(link),
    };
    let mut events = Vec::new();
    let end = run_blocking(
        m,
        &mut ports,
        &mut Outbox::new(),
        &mut Some(Input::Command(first)),
        100_000,
        &mut |e: &Event| events.push(e.clone()),
    );
    assert_eq!(end, End::Idle);
    events
}

fn print() -> Command {
    Command::Print {
        ticket: ticket(1),
        limit: Wait::NoWait,
    }
}

#[test]
fn print_drives_itself_over_the_host_ports() {
    let clock = SimClock::new();
    let mut m = machine(Direction::Bidirectional);
    let events = drive(
        &mut m,
        ScriptedQl::new(&clock, Plan::new()),
        &clock,
        print(),
    );
    assert_eq!(events.first(), Some(&Event::Started(Ok(()))));
    assert_eq!(
        events.last(),
        Some(&Event::Stepped(Step::Finished(JobOutcome::Printed)))
    );
    assert!(!m.core().needs_acknowledgement());
}

#[test]
fn in_doubt_asks_for_nothing_until_a_person_answers() {
    let clock = SimClock::new();
    let mut m = machine(Direction::Bidirectional);
    let mut printer = ScriptedQl::new(&clock, Plan::new());
    printer
        .faults
        .queue(PrinterOp::Page, PrinterEffect::DropCompleted);
    let events = drive(&mut m, printer, &clock, print());
    assert!(matches!(
        events.last(),
        Some(Event::Stepped(Step::Finished(JobOutcome::InDoubt(_))))
    ));
    let mut out = Out::new();
    for command in [Command::Status, print(), Command::Step] {
        m.handle(Input::Command(command), Ticks(0), &mut out);
        assert!(out.take_effects().is_empty());
        assert_eq!(out.take_wake(), None);
        assert_eq!(out.take_events().len(), 1);
    }
    m.core_mut().acknowledge_in_doubt();
    m.handle(Input::Command(Command::Status), Ticks(0), &mut out);
    assert_eq!(out.take_effects().len(), 1);
}

/// The one effect the machine is waiting for.
fn effect(out: &mut Out) -> (effect_machine::EffectId, PortCall) {
    let mut all = out.take_effects();
    assert_eq!(all.len(), 1, "one thing at a time");
    let (id, request) = all.remove(0);
    (id, request.call)
}

fn answer(m: &mut Printing, out: &mut Out, id: effect_machine::EffectId, result: PortResult) {
    m.handle(Input::Port(PortInput::Done(id, result)), Ticks(0), out);
}

#[test]
fn stray_results_and_early_timers_change_nothing() {
    let mut m = machine(Direction::Bidirectional);
    let mut out = Out::new();
    m.handle(Input::Command(Command::Status), Ticks(0), &mut out);
    let (id, call) = effect(&mut out);
    assert!(matches!(call, PortCall::Read { max: 512 }));
    let stray = effect_machine::EffectId(id.0 + 9);
    answer(&mut m, &mut out, stray, PortResult::Wrote(Ok(())));
    assert!(out.take_effects().is_empty() && out.take_events().is_empty());
    // Nothing there: it pauses, and a second command is turned away.
    answer(&mut m, &mut out, id, PortResult::Read(Ok(Vec::new())));
    let wake = out.take_wake().expect("a pause");
    m.handle(Input::Command(Command::Status), Ticks(0), &mut out);
    assert_eq!(out.take_events(), [Event::Status(Err(DeviceError::Busy))]);
    // Early, with the clock running: it asks for the timer again.
    m.handle(Input::Port(PortInput::Timer), Ticks(wake.0 - 1), &mut out);
    assert!(out.take_effects().is_empty());
    assert_eq!(out.take_wake(), Some(wake));
    m.handle(Input::Port(PortInput::Timer), wake, &mut out);
    assert!(matches!(effect(&mut out).1, PortCall::Read { .. }));
}

/// A host that answers a write with something else: what reached the printer
/// is unknown, so a job byte means doubt.
#[test]
fn a_wrong_kind_of_result_is_a_failed_call() {
    // A write-only link: no query, so the first write is a job chunk.
    let mut m = machine(Direction::WriteOnly);
    let mut out = Out::new();
    let mut t = ticket(1);
    t.media = print_media::MediaRequest::Size {
        width: print_media::Hmm(6200),
        length: None,
    };
    let start = Command::Start {
        ticket: t,
        limit: Wait::NoWait,
    };
    m.handle(Input::Command(start), Ticks(0), &mut out);
    assert_eq!(out.take_events(), [Event::Started(Ok(()))]);
    m.handle(Input::Command(Command::Step), Ticks(0), &mut out);
    let (id, call) = effect(&mut out);
    assert!(matches!(call, PortCall::Write { .. }));
    assert_eq!(m.core_mut().cancel(), CancelOutcome::TooLate);
    answer(&mut m, &mut out, id, PortResult::WallTime(None));
    assert_eq!(
        out.take_events(),
        [Event::Stepped(Step::Finished(JobOutcome::InDoubt(
            Doubt::Write {
                error: LinkError::Protocol,
                progress: Progress::AtLeast(0),
            }
        )))]
    );
    assert!(m.core().needs_acknowledgement());
}

#[test]
fn cancel_while_asking_and_connect() {
    let mut m = machine(Direction::Bidirectional);
    let mut out = Out::new();
    m.handle(Input::Command(Command::Connect), Ticks(0), &mut out);
    assert_eq!(out.take_events(), [Event::Connected(Ok(()))]);
    let start = Command::Start {
        ticket: ticket(1),
        limit: Wait::NoWait,
    };
    m.handle(Input::Command(start), Ticks(0), &mut out);
    let (id, _) = effect(&mut out);
    assert_eq!(m.core_mut().cancel(), CancelOutcome::Cancelled);
    // The read it was waiting for comes back to nobody.
    answer(&mut m, &mut out, id, PortResult::Read(Ok(Vec::new())));
    assert!(out.take_effects().is_empty() && out.take_events().is_empty());
    assert_eq!(m.core_mut().cancel(), CancelOutcome::NoJob);
}
