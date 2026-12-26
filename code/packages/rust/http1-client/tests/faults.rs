//! Fault injection (BR10 §4). Every collaborator call the client makes can be
//! made to fail or to lie, one at a time or several in a seeded schedule, and
//! the clock can misbehave. After each run the guarantees G1-G8 are checked:
//! no panic or hang, a typed error that keeps its cause, every connection
//! dropped, the client still usable, no call after a failure, no secret in the
//! error, and the same plan giving the same calls.

// Test code may panic; the library may not (BR10 §3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::panic_in_result_fn,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division_remainder_used
)]

mod support;

use http1_client::*;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::error::Error as _;
use std::rc::Rc;
use std::time::Duration;
use support::Rng;
use tcp_client::{ConnectOptions, TcpError};

// ── Plans and the faults a call can suffer ───────────────────────────────────

const ERRORS: [fn() -> TcpError; 8] = [
    || TcpError::DnsResolutionFailed {
        host: "h".into(),
        message: "m".into(),
    },
    || TcpError::ConnectionRefused { addr: "a".into() },
    || TcpError::Timeout {
        phase: "read".into(),
        duration: Duration::from_secs(1),
    },
    || TcpError::ConnectionReset,
    || TcpError::BrokenPipe,
    || TcpError::UnexpectedEof {
        expected: 2,
        received: 1,
    },
    || TcpError::ReadLimitExceeded { limit: 1 },
    || TcpError::IoError(std::io::Error::other("disk on fire")),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    /// The call returns `ERRORS[n]`. Fatal.
    Error(usize),
    /// A read returns a single byte: legal.
    Short,
    /// A read returns nothing, though the stream has more: a lie.
    Empty,
    /// A read returns more than was asked: a lie. Fatal.
    Overrun,
}

#[derive(Debug, Clone, Copy)]
enum Plan {
    Clean,
    FailAt { call: usize, fault: Fault },
    Seeded { seed: u64, rate_per_1024: u64 },
}

/// The operation and the place in the client that made it.
type Site = (&'static str, &'static str);

const SITES: [Site; 8] = [
    ("connect", "first"),
    ("connect", "redirect"),
    ("write", "head"),
    ("write", "body"),
    ("flush", "request"),
    ("read", "head"),
    ("read", "body"),
    ("read", "end"),
];

fn catalogue(operation: &str) -> Vec<Fault> {
    let mut faults: Vec<Fault> = (0..ERRORS.len()).map(Fault::Error).collect();
    if operation == "read" {
        faults.extend([Fault::Short, Fault::Empty, Fault::Overrun]);
    }
    faults
}

struct World {
    plan: Plan,
    rng: Rng,
    responses: Vec<&'static [u8]>,
    connections: usize,
    /// Connections opened and not yet dropped.
    open: usize,
    trace: Vec<Site>,
    injected: Vec<(usize, Fault)>,
}

impl World {
    fn call(&mut self, site: Site) -> Option<Fault> {
        let call = self.trace.len();
        self.trace.push(site);
        assert!(call < 2_000, "G1: the client does not stop");
        let fault = match self.plan {
            Plan::Clean => None,
            Plan::FailAt { call: at, fault } => (at == call).then_some(fault),
            Plan::Seeded { rate_per_1024, .. } => {
                let hit = (self.rng.below(1024) as u64) < rate_per_1024;
                hit.then(|| {
                    // Mostly legal short reads, so that a run lives long
                    // enough to meet several faults.
                    let faults = catalogue(site.0);
                    if site.0 == "read" && self.rng.below(4) != 0 {
                        Fault::Short
                    } else {
                        faults[self.rng.below(faults.len())]
                    }
                })
            }
        };
        if let Some(fault) = fault {
            self.injected.push((call, fault));
        }
        fault
    }

    fn check(&mut self, site: Site) -> Result<(), TcpError> {
        match self.call(site) {
            Some(Fault::Error(n)) => Err(ERRORS[n]()),
            _ => Ok(()),
        }
    }
}

#[derive(Clone)]
struct Net(Rc<RefCell<World>>);

impl Net {
    fn new(plan: Plan, responses: &[&'static [u8]]) -> Self {
        let seed = match plan {
            Plan::Seeded { seed, .. } => seed,
            _ => 0,
        };
        Self(Rc::new(RefCell::new(World {
            plan,
            rng: Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1),
            responses: responses.to_vec(),
            connections: 0,
            open: 0,
            trace: Vec::new(),
            injected: Vec::new(),
        })))
    }
}

impl Connector for Net {
    fn connect(
        &self,
        _host: &str,
        _port: u16,
        _options: &ConnectOptions,
    ) -> Result<Box<dyn Connection>, TcpError> {
        let mut world = self.0.borrow_mut();
        let site = if world.connections == 0 {
            "first"
        } else {
            "redirect"
        };
        world.check(("connect", site))?;
        let input = world.responses.get(world.connections).copied().unwrap_or(b"");
        world.connections += 1;
        world.open += 1;
        Ok(Box::new(Stream {
            net: self.clone(),
            input,
            given: 0,
        }))
    }
}

struct Stream {
    net: Net,
    input: &'static [u8],
    given: usize,
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.net.0.borrow_mut().open -= 1;
    }
}

impl Connection for Stream {
    fn write_all(&mut self, data: &[u8]) -> Result<(), TcpError> {
        let head = data.starts_with(b"GET ") || data.starts_with(b"POST ");
        let part = if head { "head" } else { "body" };
        self.net.0.borrow_mut().check(("write", part))
    }

    fn flush(&mut self) -> Result<(), TcpError> {
        self.net.0.borrow_mut().check(("flush", "request"))
    }

    fn read_chunk(&mut self, max_bytes: usize) -> Result<Vec<u8>, TcpError> {
        let body_at = self
            .input
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .map_or(self.input.len(), |found| found + 4);
        let part = if self.given < body_at {
            "head"
        } else if self.given < self.input.len() {
            "body"
        } else {
            "end"
        };
        // Short reads, so that faults land inside both head and body.
        let mut count = max_bytes.min(16).min(self.input.len() - self.given);
        match self.net.0.borrow_mut().call(("read", part)) {
            Some(Fault::Error(n)) => return Err(ERRORS[n]()),
            Some(Fault::Overrun) => return Ok(vec![b'x'; max_bytes + 1]),
            Some(Fault::Empty) => return Ok(Vec::new()),
            Some(Fault::Short) => count = count.min(1),
            None => {}
        }
        let chunk = self.input[self.given..self.given + count].to_vec();
        self.given += count;
        Ok(chunk)
    }
}

struct Still;

impl Clock for Still {
    fn now(&self) -> Duration {
        Duration::ZERO
    }
}

// ── Scenarios ────────────────────────────────────────────────────────────────

const OK: &[u8] = b"HTTP/1.0 200 OK\r\nContent-Length: 30\r\n\r\nabcdefghijklmnopqrstuvwxyz0123";
const EOF_BODY: &[u8] = b"HTTP/1.0 200 OK\r\n\r\nabcdefghijklmnopqrstuvwxyz0123";
const HOP: &[u8] = b"HTTP/1.0 301 Moved\r\nLocation: /n\r\nContent-Length: 1\r\n\r\nz";
const SECRET_URL: &str = "http://example.test/?key=SECRET";

fn scenarios() -> [Vec<&'static [u8]>; 4] {
    [
        vec![OK],
        vec![EOF_BODY],
        vec![HOP, OK],
        vec![HOP, EOF_BODY],
    ]
}

type Outcome = Result<HttpResponse, HttpClientError>;

fn exchange(net: &Net, post: bool) -> Outcome {
    let client = HttpClient::new();
    if post {
        client.post_form_with(net, &Still, SECRET_URL, b"SECRET=1")
    } else {
        client.get_with(net, &Still, SECRET_URL)
    }
}

fn run(plan: Plan, responses: &[&'static [u8]], post: bool) -> (Net, Outcome) {
    let net = Net::new(plan, responses);
    let outcome = exchange(&net, post);
    (net, outcome)
}

/// G2-G8 for one finished run.
fn check(net: &Net, outcome: &Outcome, plan: Plan, responses: &[&'static [u8]], post: bool) {
    let world = net.0.borrow();
    let context = format!("{plan:?} post={post} {:?} {:?}", world.injected, world.trace);
    assert_eq!(world.open, 0, "G4: {context}");

    let fatal = world
        .injected
        .iter()
        .find(|(_, fault)| matches!(fault, Fault::Error(_) | Fault::Overrun));
    if let Some(&(call, fault)) = fatal {
        assert_eq!(world.trace.len(), call + 1, "G6: {context}");
        match (fault, outcome) {
            (Fault::Error(n), Err(error @ HttpClientError::Tcp(got))) => {
                assert_eq!(got.to_string(), ERRORS[n]().to_string(), "G2: {context}");
                let source = error.source().expect("G2: the cause is kept");
                assert_eq!(source.to_string(), got.to_string());
            }
            (Fault::Overrun, Err(HttpClientError::TransportOverrun { .. })) => {}
            _ => panic!("G2: {context}: {outcome:?}"),
        }
    } else {
        // Only lies and short reads: a success, a cut body where HTTP/1.0
        // cannot know better, or a truncation error.
        let empty = world.injected.iter().any(|(_, f)| *f == Fault::Empty);
        match outcome {
            Ok(response) => {
                let whole = &EOF_BODY[EOF_BODY.len() - 30..];
                assert!(whole.starts_with(&response.body), "G3: {context}");
                if response.body.len() < 30 {
                    let until_eof = response.head.header("Content-Length").is_none();
                    assert!(empty && until_eof, "G2: {context}");
                }
            }
            Err(HttpClientError::IncompleteResponseHead) => assert!(empty, "{context}"),
            Err(HttpClientError::Tcp(TcpError::UnexpectedEof { .. })) => {
                assert!(empty, "{context}")
            }
            Err(error) => panic!("G2: {context}: {error}"),
        }
    }
    if let Err(error) = outcome {
        assert!(!format!("{error} {error:?}").contains("SECRET"), "G7: {context}");
    }
    drop(world);

    // G5: the next exchange, unfaulted, succeeds.
    let (_, after) = run(Plan::Clean, responses, post);
    assert!(after.is_ok(), "G5: {context}");

    // G8: the same plan makes the same calls and gets the same answer.
    let (again, repeat) = run(plan, responses, post);
    assert_eq!(again.0.borrow().trace, net.0.borrow().trace, "G8: {context}");
    assert_eq!(format!("{repeat:?}"), format!("{outcome:?}"), "G8: {context}");
}

/// Every fault of the catalogue at every call of every scenario; `operations`
/// picks which calls. Returns the sites reached.
fn enumerate(operations: &[&str]) -> BTreeSet<Site> {
    let mut reached = BTreeSet::new();
    for responses in scenarios() {
        for post in [false, true] {
            let (clean, outcome) = run(Plan::Clean, &responses, post);
            assert!(outcome.is_ok(), "{outcome:?}");
            let trace = clean.0.borrow().trace.clone();
            for (call, site) in trace.into_iter().enumerate() {
                if !operations.contains(&site.0) {
                    continue;
                }
                reached.insert(site);
                for fault in catalogue(site.0) {
                    let plan = Plan::FailAt { call, fault };
                    let (net, outcome) = run(plan, &responses, post);
                    check(&net, &outcome, plan, &responses, post);
                }
            }
        }
    }
    reached
}

fn sites(operations: &[&str]) -> BTreeSet<Site> {
    SITES
        .into_iter()
        .filter(|site| operations.contains(&site.0))
        .collect()
}

#[test]
fn fault_connector_every_call_site() {
    assert_eq!(enumerate(&["connect"]), sites(&["connect"]));
}

#[test]
fn fault_connection_every_call_site() {
    let operations = ["write", "flush", "read"];
    assert_eq!(enumerate(&operations), sites(&operations));
}

/// Several faults in one run, over a fixed table of seeds.
#[test]
fn fault_connection_seeded_schedules() {
    let mut outcomes = [0, 0];
    let mut most_faults = 0;
    for seed in 0..32 {
        for rate_per_1024 in [32, 256] {
            for responses in scenarios() {
                for post in [false, true] {
                    let plan = Plan::Seeded {
                        seed,
                        rate_per_1024,
                    };
                    let (net, outcome) = run(plan, &responses, post);
                    check(&net, &outcome, plan, &responses, post);
                    outcomes[usize::from(outcome.is_ok())] += 1;
                    most_faults = most_faults.max(net.0.borrow().injected.len());
                }
            }
        }
    }
    assert!(outcomes[0] > 100 && outcomes[1] > 100, "{outcomes:?}");
    assert!(most_faults > 3, "schedules never stack faults");
}

// ── Lies that never end ──────────────────────────────────────────────────────

/// Sends `head`, then `repeat` for ever.
struct Endless {
    head: &'static [u8],
    repeat: &'static [u8],
}

struct EndlessStream {
    pending: Vec<u8>,
    repeat: &'static [u8],
    reads: usize,
}

impl Connector for Endless {
    fn connect(
        &self,
        _: &str,
        _: u16,
        _: &ConnectOptions,
    ) -> Result<Box<dyn Connection>, TcpError> {
        Ok(Box::new(EndlessStream {
            pending: self.head.to_vec(),
            repeat: self.repeat,
            reads: 0,
        }))
    }
}

impl Connection for EndlessStream {
    fn write_all(&mut self, _: &[u8]) -> Result<(), TcpError> {
        Ok(())
    }
    fn flush(&mut self) -> Result<(), TcpError> {
        Ok(())
    }
    fn read_chunk(&mut self, max_bytes: usize) -> Result<Vec<u8>, TcpError> {
        self.reads += 1;
        assert!(self.reads < 2_000, "G1: the client does not stop");
        if self.pending.is_empty() {
            self.pending = self.repeat.to_vec();
        }
        let count = max_bytes.min(self.pending.len());
        Ok(self.pending.drain(..count).collect())
    }
}

#[test]
fn fault_connection_a_stream_that_never_ends_meets_a_limit() {
    let client = HttpClient {
        max_head_bytes: 512,
        max_body_bytes: 512,
        ..HttpClient::new()
    };
    let get = |head, repeat| client.get_with(&Endless { head, repeat }, &Still, SECRET_URL);
    assert!(matches!(
        get(b"", b"x"),
        Err(HttpClientError::ResponseHeadTooLarge { .. })
    ));
    assert!(matches!(
        get(b"HTTP/1.0 200 OK\r\n\r\n", b"x"),
        Err(HttpClientError::ResponseBodyTooLarge { .. })
    ));
    assert!(matches!(
        get(b"", b"HTTP/1.1 100 Continue\r\n\r\n"),
        Err(HttpClientError::TooManyInterimResponses { .. })
    ));
}

/// A connector that hands back a stream to someone else cannot be detected
/// without TLS. What holds: the request still names the authority that was
/// asked for, and carries nothing from the earlier hop.
#[test]
fn fault_connector_a_stream_for_the_wrong_authority_gets_no_more_than_asked() {
    let fake = support::Fake::serving(&[
        b"HTTP/1.0 302 Found\r\nLocation: http://other.test/x\r\n\r\n",
        b"HTTP/1.0 200 OK\r\nContent-Length: 6\r\n\r\nwrong!",
    ]);
    let got = HttpClient::new()
        .post_form_with(&fake, &fake, "http://example.test/", b"SECRET")
        .unwrap();
    assert_eq!(got.final_url, "http://other.test/x");
    let request = String::from_utf8(fake.0.borrow().requests[1].clone()).unwrap();
    assert!(request.starts_with("GET /x HTTP/1.0\r\nHost: other.test\r\n"));
    assert!(!request.contains("SECRET") && !request.contains("example.test"));
}

// ── The clock ────────────────────────────────────────────────────────────────

/// Replays `steps`, then stays on the last one.
struct Times {
    steps: Vec<Duration>,
    next: RefCell<usize>,
}

impl Clock for Times {
    fn now(&self) -> Duration {
        let mut next = self.next.borrow_mut();
        let now = self.steps[(*next).min(self.steps.len() - 1)];
        *next += 1;
        now
    }
}

fn timed(steps: Vec<Duration>) -> (Net, Outcome) {
    let net = Net::new(Plan::Clean, &[HOP, OK]);
    let clock = Times {
        steps,
        next: RefCell::new(0),
    };
    let outcome = HttpClient::new().get_with(&net, &clock, SECRET_URL);
    (net, outcome)
}

fn on_time_or_late(steps: Vec<Duration>) -> bool {
    let (net, outcome) = timed(steps.clone());
    assert_eq!(net.0.borrow().open, 0, "G4: {steps:?}");
    let (again, repeat) = timed(steps.clone());
    assert_eq!(again.0.borrow().trace, net.0.borrow().trace, "G8: {steps:?}");
    assert_eq!(format!("{repeat:?}"), format!("{outcome:?}"), "G8");
    match outcome {
        Ok(_) => true,
        Err(HttpClientError::DeadlineExceeded { .. }) => false,
        Err(other) => panic!("{steps:?}: {other}"),
    }
}

/// A stalled clock, leaps of every size, the top of `Duration` and a clock
/// that runs backwards: the call ends, successfully or by its deadline.
#[test]
fn fault_clock_stalls_leaps_and_saturation() {
    let seconds = Duration::from_secs;
    let near_max = Duration::MAX - seconds(1);
    for stalled in [Duration::ZERO, seconds(1 << 40), Duration::MAX] {
        assert!(on_time_or_late(vec![stalled]), "{stalled:?}");
    }
    for leap in [seconds(301), seconds(86_400 * 30), near_max, Duration::MAX] {
        assert!(!on_time_or_late(vec![Duration::ZERO, leap]), "{leap:?}");
        // The same leap after the exchange is under way.
        assert!(!on_time_or_late(vec![seconds(0), seconds(1), seconds(1), leap]));
    }
    // Saturating: from just under the top, the top is one second on.
    assert!(on_time_or_late(vec![near_max, Duration::MAX]));
    // Backwards is no time at all.
    assert!(on_time_or_late(vec![seconds(500), seconds(100), Duration::ZERO]));
}

/// Seeded jitter: random forward and backward steps.
#[test]
fn fault_clock_seeded_schedules() {
    let mut ends = [0, 0];
    for seed in 0..32u64 {
        let mut rng = Rng(seed.wrapping_mul(0x2545_f491_4f6c_dd1d) | 1);
        let mut now = 1_000u64;
        let steps = (0..40)
            .map(|_| {
                now = match rng.below(8) {
                    0 => now.saturating_sub(rng.below(100) as u64),
                    1 => now + rng.below(400) as u64,
                    _ => now + rng.below(8) as u64,
                };
                Duration::from_secs(now)
            })
            .collect();
        ends[usize::from(on_time_or_late(steps))] += 1;
    }
    assert!(ends[0] > 0 && ends[1] > 0, "{ends:?}");
}

/// A clock that steps back must not hand time back: the socket timeouts of
/// the next hop stay cut to what was left.
#[test]
fn fault_clock_a_step_back_returns_no_time() {
    let fake = support::Fake::serving(&[HOP, OK]);
    let clock = Times {
        // Start, then 290 of the 300 seconds gone, then the clock resets.
        steps: vec![
            Duration::ZERO,
            Duration::from_secs(290),
            Duration::ZERO,
        ],
        next: RefCell::new(0),
    };
    HttpClient::new()
        .get_with(&fake, &clock, SECRET_URL)
        .unwrap();
    let options = fake.0.borrow().options.clone();
    assert_eq!(options.len(), 2);
    for hop in options {
        assert_eq!(hop.connect_timeout, Duration::from_secs(10));
        assert_eq!(hop.read_timeout, Some(Duration::from_secs(10)));
    }
}
