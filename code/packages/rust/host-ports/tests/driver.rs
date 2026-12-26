//! A small machine run against all six ports through their effect twins: what
//! a shell would see, performed by the blocking driver.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use effect_machine::{EffectId, End, Lapsed, Machine, Outbox};
use host_ports::effect::{
    run_blocking, PortCall, PortInput, PortRequest, PortResult, Ports, RandomBytes, MAX_RANDOM,
};
use host_ports::fake::*;
use host_ports::*;
use mono_clock::{MonoClock, SimClock};

/// Performs its script one call at a time; a timer starts it, and a failed
/// call is retried once after a pause.
struct Script {
    calls: Vec<PortCall>,
    next: usize,
    retried: bool,
    waiting: Option<EffectId>,
}

struct Input(PortInput);

impl From<PortInput> for Input {
    fn from(input: PortInput) -> Self {
        Input(input)
    }
}

impl Script {
    fn new(calls: Vec<PortCall>) -> Self {
        Script {
            calls,
            next: 0,
            retried: false,
            waiting: None,
        }
    }
    fn send(&mut self, now: Ticks, out: &mut Outbox<PortRequest, PortResult>) {
        if let Some(call) = self.calls.get(self.next) {
            let deadline = now.saturating_add(Duration::from_secs(1));
            self.waiting = Some(out.effect(PortRequest {
                call: call.clone(),
                deadline,
            }));
        }
    }
}

impl Machine for Script {
    type Input = Input;
    type Effect = PortRequest;
    type Event = PortResult;
    /// A lapsed call is never asked again: the script stops.
    fn lapsed(_: Lapsed<Input>) -> Input {
        Input(PortInput::Done(EffectId(0), PortResult::WallTime(None)))
    }
    fn handle(&mut self, input: Input, now: Ticks, out: &mut Outbox<PortRequest, PortResult>) {
        match input.0 {
            PortInput::Timer => self.send(now, out),
            PortInput::Done(id, result) => {
                if self.waiting != Some(id) {
                    return;
                }
                let failed = matches!(result, PortResult::Http(Err(_)));
                out.event(result);
                if failed && !self.retried {
                    self.retried = true;
                    out.wake_at(now.saturating_add(Duration::from_secs(2)));
                } else {
                    self.next += 1;
                    self.send(now, out);
                }
            }
        }
    }
}

struct Host {
    sim: SimClock,
    connector: FakeConnector,
    http: FakeHttp,
    secrets: FakeSecrets,
    journal: FakeJournal,
    wall: FakeWallClock,
    entropy: FakeEntropy,
    facts: FakeFacts,
}

impl Host {
    fn new() -> Self {
        let sim = SimClock::new();
        let properties = LinkProperties {
            direction: Direction::Bidirectional,
            duplex: Duplex::Full,
            delivery: device_link::Delivery::Acked,
            epoch: 0,
        };
        Host {
            connector: FakeConnector::new(sim.clone(), properties),
            http: FakeHttp::new(sim.clone(), Box::new(host_ports::conformance::fake_server)),
            secrets: FakeSecrets::new(),
            journal: FakeJournal::new(),
            wall: FakeWallClock::new(1_700_000_000),
            entropy: FakeEntropy::new(),
            facts: FakeFacts::default(),
            sim,
        }
    }

    fn run(&mut self, calls: Vec<PortCall>) -> (End, Vec<PortResult>) {
        let mut pacer = self.sim.clone();
        let mut ports = Ports {
            connector: &mut self.connector,
            http: &mut self.http,
            secrets: &mut self.secrets,
            journal: &mut self.journal,
            clock: &self.sim,
            pacer: &mut pacer,
            wall: &self.wall,
            entropy: &mut self.entropy,
            facts: &mut self.facts,
            link: None,
        };
        let mut seen = Vec::new();
        let end = run_blocking(
            &mut Script::new(calls),
            &mut ports,
            &mut Outbox::new(),
            &mut Some(PortInput::Timer.into()),
            100,
            &mut |r: &PortResult| seen.push(r.clone()),
        );
        (end, seen)
    }
}

fn echo() -> PortCall {
    PortCall::Http {
        request: HttpRequest {
            method: Method::Post,
            url: "https://x.test/echo".into(),
            headers: Vec::new(),
            body: b"hi".to_vec(),
            max_response: 16,
        },
    }
}

#[test]
fn every_call_reaches_its_port_and_answers_with_its_result() {
    let token = Secret::new("t");
    let slot = Slot::PairedServer;
    let (end, seen) = Host::new().run(vec![
        PortCall::Connect,
        PortCall::Read { max: usize::MAX },
        PortCall::Write { bytes: vec![1] },
        PortCall::Connect,
        PortCall::CloseLink,
        PortCall::CloseLink,
        PortCall::SecretSave {
            slot,
            value: token.clone(),
        },
        PortCall::SecretLoad { slot },
        PortCall::SecretDelete { slot },
        PortCall::JournalAppend {
            bytes: b"ab".to_vec(),
        },
        PortCall::JournalTruncate { len: 1 },
        PortCall::JournalLoad,
        PortCall::JournalReplace { bytes: Vec::new() },
        PortCall::WallTime,
        PortCall::Random { len: 2 },
        PortCall::DeviceFacts,
        PortCall::UsbFacts,
    ]);
    assert_eq!(end, End::Idle);
    assert!(matches!(seen[0], PortResult::Connected(Ok(p)) if p.epoch == 1));
    assert!(matches!(seen[3], PortResult::Connected(Ok(p)) if p.epoch == 2));
    let mut rest = seen;
    rest.remove(3);
    rest.remove(0);
    assert_eq!(
        rest,
        vec![
            PortResult::Read(Ok(vec![1])),
            PortResult::Wrote(Ok(())),
            PortResult::LinkClosed(Ok(())),
            PortResult::LinkClosed(Ok(())),
            PortResult::SecretSaved(Ok(())),
            PortResult::SecretLoaded(Ok(Some(token))),
            PortResult::SecretDeleted(Ok(())),
            PortResult::JournalAppended(Ok(())),
            PortResult::JournalTruncated(Ok(())),
            PortResult::JournalLoaded(Ok(b"a".to_vec())),
            PortResult::JournalReplaced(Ok(())),
            PortResult::WallTime(Some(1_700_000_000)),
            PortResult::Random(Ok(RandomBytes(vec![1, 2]))),
            PortResult::DeviceFacts(Ok(DeviceFacts::default())),
            PortResult::UsbFacts(Ok(Vec::new())),
        ]
    );
}

#[test]
fn with_no_link_nothing_is_sent_and_random_is_bounded() {
    let (_, seen) = Host::new().run(vec![
        PortCall::Write { bytes: vec![1] },
        PortCall::Read { max: 1 },
        PortCall::Random {
            len: MAX_RANDOM + 1,
        },
    ]);
    assert_eq!(
        seen,
        vec![
            PortResult::Wrote(Err(WriteError::nothing_sent(LinkError::Closed))),
            PortResult::Read(Err(LinkError::Closed)),
            PortResult::Random(Err(EntropyError::Unavailable)),
        ]
    );
}

#[test]
fn a_failed_request_waits_then_retries_and_succeeds() {
    let mut host = Host::new();
    host.http.inject(HttpEffect::Fail(HttpError::Offline));
    let (end, seen) = host.run(vec![echo()]);
    assert_eq!(end, End::Idle);
    assert_eq!(seen[0], PortResult::Http(Err(HttpError::Offline)));
    assert!(matches!(&seen[1], PortResult::Http(Ok(r)) if r.body == b"hi"));
    assert_eq!(host.sim.now(), Ticks(2_000_000), "it waited on the pacer");
}

/// Asks for each call once, a second from now, and says how each one ended.
/// It never asks again for a call that lapsed.
struct Once(Vec<PortCall>, usize);

enum Said {
    Port(PortInput),
    Lapsed(Lapsed<Said>),
}

impl From<PortInput> for Said {
    fn from(input: PortInput) -> Self {
        Said::Port(input)
    }
}

impl Machine for Once {
    type Input = Said;
    type Effect = PortRequest;
    type Event = &'static str;
    fn lapsed(lapsed: Lapsed<Said>) -> Said {
        Said::Lapsed(lapsed)
    }
    fn handle(&mut self, input: Said, now: Ticks, out: &mut Outbox<PortRequest, &'static str>) {
        match input {
            Said::Port(PortInput::Timer) => {}
            Said::Port(PortInput::Done(..)) => out.event("done"),
            Said::Lapsed(Lapsed::InDoubt { late, .. }) => out.event(match late {
                Some(_) => "in doubt, late",
                None => "in doubt",
            }),
            Said::Lapsed(Lapsed::NotStarted { .. }) => out.event("not started"),
            Said::Lapsed(_) => out.event("to a person"),
        }
        if let Some(call) = self.0.get(self.1) {
            self.1 += 1;
            out.effect(PortRequest {
                call: call.clone(),
                deadline: now.saturating_add(Duration::from_secs(1)),
            });
        }
    }
}

/// A wake-up that is already due is delivered without pausing.
#[test]
fn a_due_wake_up_needs_no_pause() {
    struct Due(bool);
    impl Machine for Due {
        type Input = Said;
        type Effect = PortRequest;
        type Event = ();
        fn lapsed(lapsed: Lapsed<Said>) -> Said {
            Said::Lapsed(lapsed)
        }
        fn handle(&mut self, _: Said, now: Ticks, out: &mut Outbox<PortRequest, ()>) {
            if !std::mem::replace(&mut self.0, true) {
                out.wake_at(now);
            }
        }
    }
    let mut host = Host::new();
    let mut pacer = host.sim.clone();
    let mut ports = Ports {
        connector: &mut host.connector,
        http: &mut host.http,
        secrets: &mut host.secrets,
        journal: &mut host.journal,
        clock: &host.sim,
        pacer: &mut pacer,
        wall: &host.wall,
        entropy: &mut host.entropy,
        facts: &mut host.facts,
        link: None,
    };
    let end = run_blocking(
        &mut Due(false),
        &mut ports,
        &mut Outbox::new(),
        &mut Some(PortInput::Timer.into()),
        10,
        &mut |()| {},
    );
    assert_eq!(end, End::Idle);
    assert_eq!(host.sim.now(), Ticks(0));
}

/// Inject: a journal append that takes longer than it had. Handle: the
/// machine hears `InDoubt`, and it was written once. Recover: the
/// next call is performed and answers normally.
#[test]
fn a_late_call_is_in_doubt_once_and_the_next_one_works() {
    let mut host = Host::new();
    // A port with no deadline of its own: only the driver can notice.
    struct SlowJournal<'a>(&'a mut FakeJournal, SimClock, bool);
    impl JournalStore for SlowJournal<'_> {
        fn load(&mut self) -> Result<Vec<u8>, JournalError> {
            self.0.load()
        }
        fn append(&mut self, bytes: &[u8]) -> Result<(), JournalError> {
            if std::mem::take(&mut self.2) {
                self.1.advance(Duration::from_secs(5));
            }
            self.0.append(bytes)
        }
        fn replace(&mut self, bytes: &[u8]) -> Result<(), JournalError> {
            self.0.replace(bytes)
        }
        fn truncate(&mut self, len: usize) -> Result<(), JournalError> {
            self.0.truncate(len)
        }
    }
    let append = |bytes: &[u8]| PortCall::JournalAppend {
        bytes: bytes.to_vec(),
    };
    let mut journal = SlowJournal(&mut host.journal, host.sim.clone(), true);
    let mut pacer = host.sim.clone();
    let mut ports = Ports {
        connector: &mut host.connector,
        http: &mut host.http,
        secrets: &mut host.secrets,
        journal: &mut journal,
        clock: &host.sim,
        pacer: &mut pacer,
        wall: &host.wall,
        entropy: &mut host.entropy,
        facts: &mut host.facts,
        link: None,
    };
    let mut seen = Vec::new();
    let end = run_blocking(
        &mut Once(vec![append(b"a"), append(b"b")], 0),
        &mut ports,
        &mut Outbox::new(),
        &mut Some(PortInput::Timer.into()),
        100,
        &mut |e: &&str| seen.push(*e),
    );
    assert_eq!(end, End::Idle);
    assert_eq!(seen, ["in doubt, late", "done"]);
    assert_eq!(host.journal.durable(), b"ab", "each was written once");
}

/// Connecting again closes the link it replaces, and so does `CloseLink`.
#[test]
fn a_replaced_link_is_closed_not_forgotten() {
    struct Counted(MemoryLink, Rc<Cell<u32>>);
    impl ByteLink for Counted {
        fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
            self.0.write(data, wait)
        }
        fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
            self.0.read(buf, wait)
        }
        fn properties(&self) -> LinkProperties {
            self.0.properties()
        }
        fn close(&mut self) -> Result<(), LinkError> {
            self.1.set(self.1.get() + 1);
            self.0.close()
        }
    }
    struct Counting(SimClock, Rc<Cell<u32>>);
    impl Connector for Counting {
        type Link = Counted;
        fn connect(&mut self, _: Wait) -> Result<Counted, ConnectError> {
            let properties = LinkProperties {
                direction: Direction::Bidirectional,
                duplex: Duplex::Full,
                delivery: device_link::Delivery::Acked,
                epoch: 1,
            };
            let link = MemoryLink::new(self.0.clone(), properties, Default::default());
            Ok(Counted(link, self.1.clone()))
        }
    }
    let mut host = Host::new();
    let closed = Rc::new(Cell::new(0));
    let mut connector = Counting(host.sim.clone(), closed.clone());
    let mut pacer = host.sim.clone();
    let mut ports = Ports {
        connector: &mut connector,
        http: &mut host.http,
        secrets: &mut host.secrets,
        journal: &mut host.journal,
        clock: &host.sim,
        pacer: &mut pacer,
        wall: &host.wall,
        entropy: &mut host.entropy,
        facts: &mut host.facts,
        link: None,
    };
    let perform = |ports: &mut Ports<'_, Counting>, call| {
        ports.perform(PortRequest {
            call,
            deadline: Ticks(u64::MAX),
        })
    };
    perform(&mut ports, PortCall::Connect);
    assert_eq!(closed.get(), 0);
    perform(&mut ports, PortCall::Connect);
    assert_eq!(closed.get(), 1, "the old link");
    perform(&mut ports, PortCall::CloseLink);
    assert_eq!(closed.get(), 2);
}
