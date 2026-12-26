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
                    // A body that ends early is rare by chance and is what
                    // G2 and G3 are about, so it is picked half the time.
                    let faults = catalogue(site.0);
                    if site.0 == "read" && self.rng.below(4) != 0 {
                        Fault::Short
                    } else if site == ("read", "body") && self.rng.below(2) == 0 {
                        Fault::Empty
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

fn exchange(client: &HttpClient, net: &Net, post: bool) -> Outcome {
    if post {
        client.post_form_with(net, &Still, SECRET_URL, b"SECRET=1")
    } else {
        client.get_with(net, &Still, SECRET_URL)
    }
}

/// One exchange; the client and the connector come back to be used again.
fn run(plan: Plan, responses: &[&'static [u8]], post: bool) -> (HttpClient, Net, Outcome) {
    let client = HttpClient::new();
    let net = Net::new(plan, responses);
    let outcome = exchange(&client, &net, post);
    (client, net, outcome)
}

/// G2-G8 for one finished run.
fn check(
    client: &HttpClient,
    net: &Net,
    outcome: &Outcome,
    plan: Plan,
    responses: &[&'static [u8]],
    post: bool,
) {
    let world = net.0.borrow();
    let context = format!("{plan:?} post={post} {:?} {:?}", world.injected, world.trace);
    assert_eq!(world.open, 0, "G4: {context}");
    // Before G2, so that a secret carried by a wrong error is named as one.
    if let Err(error) = outcome {
        assert!(!format!("{error} {error:?}").contains("SECRET"), "G7: {context}");
    }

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
    let trace = world.trace.clone();
    drop(world);

    // G5: the same client, over the same connector, then succeeds unfaulted.
    {
        let mut world = net.0.borrow_mut();
        world.plan = Plan::Clean;
        world.connections = 0;
    }
    let after = exchange(client, net, post);
    assert!(after.is_ok(), "G5: {context}: {after:?}");
    assert_eq!(net.0.borrow().open, 0, "G5: {context}");

    // G8: the same plan makes the same calls and gets the same answer.
    let (_, again, repeat) = run(plan, responses, post);
    assert_eq!(again.0.borrow().trace, trace, "G8: {context}");
    assert_eq!(format!("{repeat:?}"), format!("{outcome:?}"), "G8: {context}");
}

/// Every fault of the catalogue at every call of every scenario; `operations`
/// picks which calls. Returns the sites reached.
fn enumerate(operations: &[&str]) -> BTreeSet<Site> {
    let mut reached = BTreeSet::new();
    for responses in scenarios() {
        for post in [false, true] {
            let (_, clean, outcome) = run(Plan::Clean, &responses, post);
            assert!(outcome.is_ok(), "{outcome:?}");
            let trace = clean.0.borrow().trace.clone();
            for (call, site) in trace.into_iter().enumerate() {
                if !operations.contains(&site.0) {
                    continue;
                }
                reached.insert(site);
                for fault in catalogue(site.0) {
                    let plan = Plan::FailAt { call, fault };
                    let (client, net, outcome) = run(plan, &responses, post);
                    check(&client, &net, &outcome, plan, &responses, post);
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
    // Runs that met a body cut short, and nothing fatal: G2 and G3 are only
    // put to the test by these.
    let mut cut_bodies = 0;
    for seed in 0..32 {
        for rate_per_1024 in [32, 256] {
            for responses in scenarios() {
                for post in [false, true] {
                    let plan = Plan::Seeded {
                        seed,
                        rate_per_1024,
                    };
                    let (client, net, outcome) = run(plan, &responses, post);
                    // `check` reuses the connector, so count first.
                    most_faults = most_faults.max(net.0.borrow().injected.len());
                    check(&client, &net, &outcome, plan, &responses, post);
                    outcomes[usize::from(outcome.is_ok())] += 1;
                    let cut = matches!(
                        outcome,
                        Err(HttpClientError::Tcp(TcpError::UnexpectedEof { expected: 30, .. }))
                    );
                    cut_bodies += usize::from(cut);
                }
            }
        }
    }
    assert!(outcomes[0] > 100 && outcomes[1] > 100, "{outcomes:?}");
    assert!(most_faults > 3, "schedules never stack faults");
    assert!(cut_bodies > 0, "no schedule cuts a body short");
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

/// A stream that has ended stays ended: empty reads for ever. The client takes
/// the first one as the end, in a head and in a body of declared length.
#[test]
fn fault_connection_a_stream_that_has_ended_is_not_read_for_ever() {
    let client = HttpClient::new();
    let get = |head| client.get_with(&Endless { head, repeat: b"" }, &Still, SECRET_URL);
    assert!(matches!(
        get(b"HTTP/1.0 200 OK\r\n"),
        Err(HttpClientError::IncompleteResponseHead)
    ));
    assert!(matches!(
        get(b"HTTP/1.0 200 OK\r\nContent-Length: 9\r\n\r\nabc"),
        Err(HttpClientError::Tcp(TcpError::UnexpectedEof {
            expected: 9,
            received: 3
        }))
    ));
    assert_eq!(get(b"HTTP/1.0 200 OK\r\n\r\nabc").unwrap().body, b"abc");
}

/// A meter that panics at its first report.
struct Broken;

impl WorkMeter for Broken {
    fn scanned(&self, _: usize) {
        panic!("broken meter");
    }
}

/// The client catches no panic of a collaborator: it reaches the caller, the
/// connection is dropped on the way, and the same client and connector work
/// afterwards.
#[test]
fn fault_meter_a_panic_reaches_the_caller_and_leaves_the_client_usable() {
    let client = HttpClient::new();
    let net = Net::new(Plan::Clean, &[OK]);
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        client.get_metered_with(&net, &Still, &Broken, SECRET_URL)
    }));
    let panic = unwound.expect_err("the panic reaches the caller");
    assert_eq!(panic.downcast_ref::<&str>(), Some(&"broken meter"));
    assert_eq!(net.0.borrow().open, 0, "G4");
    net.0.borrow_mut().connections = 0;
    assert!(exchange(&client, &net, false).is_ok(), "G5");
}

/// What a lying connector hands over in place of the stream asked for.
#[derive(Debug, Clone, Copy)]
enum Lie {
    /// A connection to the first hop's server, which answers as itself again.
    WrongAuthority,
    /// A pooled stream with the tail of an earlier response still in it.
    Stale,
    /// A stream that was already closed.
    Closed,
}

const AWAY: &[u8] = b"HTTP/1.0 302 Found\r\nLocation: http://other.test/x\r\n\r\n";

/// Tells the truth on the first connect and lies on every later one.
struct Liar {
    lie: Lie,
    fake: support::Fake,
}

impl Connector for Liar {
    fn connect(
        &self,
        host: &str,
        port: u16,
        options: &ConnectOptions,
    ) -> Result<Box<dyn Connection>, TcpError> {
        // A client that never stops following is stopped here.
        assert!(self.fake.0.borrow().hosts.len() < 100, "G1: the client does not stop");
        if !self.fake.0.borrow().hosts.is_empty() {
            let answer: &[u8] = match self.lie {
                Lie::WrongAuthority => AWAY,
                Lie::Stale => b"of the last body\r\n\r\nHTTP/1.0 200 OK\r\n\r\nold",
                Lie::Closed => b"",
            };
            self.fake.0.borrow_mut().responses = [answer.to_vec()].into();
        }
        self.fake.connect(host, port, options)
    }
}

/// Without TLS a stream cannot be told from the one asked for. What holds under
/// each lie: a typed end, one connect per hop up to the redirect limit, and
/// each request naming the authority the client meant, with nothing from the
/// first hop's body or URL.
#[test]
fn fault_connector_a_stream_that_is_not_the_one_asked_for() {
    for lie in [Lie::WrongAuthority, Lie::Stale, Lie::Closed] {
        let liar = Liar {
            lie,
            fake: support::Fake::serving(&[AWAY]),
        };
        let client = HttpClient::new();
        let got = client.post_form_with(&liar, &liar.fake, "http://example.test/", b"SECRET");
        let hops = match (lie, got) {
            // The wrong server redirects "back": bounded, not followed forever.
            (Lie::WrongAuthority, Err(HttpClientError::TooManyRedirects { limit: 5 })) => 6,
            (Lie::Stale, Err(HttpClientError::Http(_))) => 2,
            (Lie::Closed, Err(HttpClientError::IncompleteResponseHead)) => 2,
            (lie, got) => panic!("{lie:?}: {got:?}"),
        };
        let script = liar.fake.0.borrow();
        assert_eq!(script.requests.len(), hops, "{lie:?}");
        for request in &script.requests[1..] {
            let request = String::from_utf8(request.clone()).unwrap();
            assert!(request.starts_with("GET /x HTTP/1.0\r\nHost: other.test\r\n"));
            assert!(!request.contains("SECRET") && !request.contains("example.test"));
        }
    }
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
    // A step back and then the top: what was spent plus the leap is past the
    // largest `Duration`, and must not overflow.
    assert!(!on_time_or_late(vec![seconds(0), seconds(2), seconds(0), Duration::MAX]));
    // Saturating: from just under the top, the top is one second on.
    assert!(on_time_or_late(vec![near_max, Duration::MAX]));
    // Backwards is no time at all.
    assert!(on_time_or_late(vec![seconds(500), seconds(100), Duration::ZERO]));
}

/// What happens to the clock at one reading.
#[derive(Debug, Clone, Copy)]
enum ClockFault {
    /// From this reading on it is an hour ahead.
    Leap,
    /// From this reading on it repeats the one before.
    Stall,
    /// From this reading on it is 1000 s behind, and still running.
    StepBack,
}

/// One second a reading, with one fault from reading `at` on.
struct Ticking {
    fault: Option<(usize, ClockFault)>,
    calls: RefCell<usize>,
}

impl Clock for Ticking {
    fn now(&self) -> Duration {
        let call = *self.calls.borrow();
        *self.calls.borrow_mut() += 1;
        let plain = |call: usize| Duration::from_secs(10_000 + call as u64);
        match self.fault {
            Some((at, fault)) if call >= at => match fault {
                ClockFault::Leap => plain(call) + Duration::from_secs(3600),
                ClockFault::Stall => plain(at.saturating_sub(1)),
                ClockFault::StepBack => plain(call) - Duration::from_secs(1000),
            },
            _ => plain(call),
        }
    }
}

fn ticking(
    fault: Option<(usize, ClockFault)>,
    responses: &[&'static [u8]],
    post: bool,
) -> (Net, Outcome, usize) {
    let net = Net::new(Plan::Clean, responses);
    let clock = Ticking {
        fault,
        calls: RefCell::new(0),
    };
    let client = HttpClient::new();
    let outcome = if post {
        client.post_form_with(&net, &clock, SECRET_URL, b"SECRET=1")
    } else {
        client.get_with(&net, &clock, SECRET_URL)
    };
    let calls = *clock.calls.borrow();
    (net, outcome, calls)
}

/// A leap, a stall and a step back at every reading of every scenario (BR10
/// §4.5). A leap after the first reading ends the call at that reading; a
/// leap at the first only moves the origin; a stall or a step back changes
/// nothing.
#[test]
fn fault_clock_every_reading() {
    for responses in scenarios() {
        for post in [false, true] {
            let (clean, outcome, readings) = ticking(None, &responses, post);
            assert!(outcome.is_ok(), "{outcome:?}");
            let body = outcome.unwrap().body;
            let calls = clean.0.borrow().trace.clone();
            for at in 0..readings {
                for fault in [ClockFault::Leap, ClockFault::Stall, ClockFault::StepBack] {
                    let context = format!("{fault:?} at {at} post={post}");
                    let (net, outcome, read) = ticking(Some((at, fault)), &responses, post);
                    assert_eq!(net.0.borrow().open, 0, "G4: {context}");
                    let trace = net.0.borrow().trace.clone();
                    if matches!(fault, ClockFault::Leap) && at > 0 {
                        assert!(
                            matches!(outcome, Err(HttpClientError::DeadlineExceeded { .. })),
                            "{context}: {outcome:?}"
                        );
                        assert_eq!(read, at + 1, "no reading after: {context}");
                        assert!(calls.starts_with(&trace), "{context}");
                    } else {
                        assert_eq!(outcome.expect("on time").body, body, "{context}");
                        assert_eq!((read, trace), (readings, calls.clone()), "{context}");
                    }
                }
            }
        }
    }
}

/// Seeded jitter: random forward and backward steps. The expected end of each
/// schedule is worked out here: the call fails at the first reading by which
/// the forward steps add up to the limit.
#[test]
fn fault_clock_seeded_schedules() {
    // The readings a successful call makes, taken on a clock that stands still.
    let still = {
        let clock = Times {
            steps: vec![Duration::ZERO],
            next: RefCell::new(0),
        };
        let net = Net::new(Plan::Clean, &[HOP, OK]);
        HttpClient::new()
            .get_with(&net, &clock, SECRET_URL)
            .unwrap();
        let readings = *clock.next.borrow();
        readings
    };
    let mut ends = [0, 0];
    for seed in 0..32u64 {
        let mut rng = Rng(seed.wrapping_mul(0x2545_f491_4f6c_dd1d) | 1);
        let mut now = 1_000u64;
        let steps: Vec<u64> = (0..still)
            .map(|_| {
                now = match rng.below(8) {
                    0 => now.saturating_sub(rng.below(100) as u64),
                    1 => now + rng.below(400) as u64,
                    _ => now + rng.below(8) as u64,
                };
                now
            })
            .collect();
        let mut spent = 0;
        let late_at = (1..steps.len()).find(|&i| {
            spent += steps[i].saturating_sub(steps[i - 1]);
            spent >= DEFAULT_TOTAL_TIMEOUT.as_secs()
        });
        let clock = Times {
            steps: steps.iter().map(|&s| Duration::from_secs(s)).collect(),
            next: RefCell::new(0),
        };
        let net = Net::new(Plan::Clean, &[HOP, OK]);
        let outcome = HttpClient::new().get_with(&net, &clock, SECRET_URL);
        let readings = *clock.next.borrow();
        match late_at {
            Some(at) => {
                assert!(
                    matches!(outcome, Err(HttpClientError::DeadlineExceeded { .. })),
                    "seed {seed}: {outcome:?}"
                );
                assert_eq!(readings, at + 1, "seed {seed}");
            }
            None => {
                assert!(outcome.is_ok(), "seed {seed}: {outcome:?}");
                assert_eq!(readings, still, "seed {seed}");
            }
        }
        assert_eq!(net.0.borrow().open, 0, "seed {seed}");
        ends[usize::from(late_at.is_none())] += 1;
    }
    assert!(ends[0] > 0 && ends[1] > 0, "{ends:?}");
}

/// After a step back the clock counts again at once: the deadline does not
/// wait for the clock to pass where it was.
#[test]
fn fault_clock_after_a_step_back_time_still_counts() {
    /// Reads 1000 s, then 710 s and one second more each time.
    struct SetBack(RefCell<u64>);
    impl Clock for SetBack {
        fn now(&self) -> Duration {
            let call = *self.0.borrow();
            *self.0.borrow_mut() += 1;
            Duration::from_secs(if call == 0 { 1000 } else { 709 + call })
        }
    }
    let client = HttpClient {
        total_timeout: Duration::from_secs(10),
        ..HttpClient::new()
    };
    let clock = SetBack(RefCell::new(0));
    // A byte a read, so there are far more than ten readings to go.
    let fake = support::Fake::serving(&[OK]);
    fake.0.borrow_mut().segment = 1;
    let got = client.get_with(&fake, &clock, SECRET_URL);
    assert!(matches!(
        got,
        Err(HttpClientError::DeadlineExceeded { .. })
    ));
    // The origin, the step back, then the ten seconds, one a reading.
    assert_eq!(*clock.0.borrow(), 12);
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
