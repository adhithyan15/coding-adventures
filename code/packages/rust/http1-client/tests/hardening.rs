//! Limits, strict parsing, interim responses, the deadline, fault injection
//! and properties, all against a fake transport and a fake clock.

use http1_client::*;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;
use tcp_client::{ConnectOptions, TcpError};

// ── Fake transport ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
enum Op {
    Connect,
    Write,
    Flush,
    Read,
}

#[derive(Default)]
struct Script {
    responses: VecDeque<Vec<u8>>,
    ops: Vec<Op>,
    /// (zero-based operation, fault to raise there).
    fault: Option<(usize, fn() -> TcpError)>,
    /// Largest piece one read hands out; 0 means no cap.
    segment: usize,
    /// Time that passes during each operation.
    tick: Duration,
    now: Duration,
    /// Extra bytes a read returns beyond what was asked (a broken transport).
    overrun: usize,
    requested_reads: Vec<usize>,
    requests: Vec<Vec<u8>>,
    hosts: Vec<(String, u16)>,
    options: Vec<ConnectOptions>,
}

impl Script {
    fn step(&mut self, op: Op) -> Result<(), TcpError> {
        self.ops.push(op);
        self.now += self.tick;
        match self.fault {
            Some((at, fault)) if at == self.ops.len() - 1 => Err(fault()),
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Script>>);

impl Fake {
    fn serving(responses: &[&[u8]]) -> Self {
        let fake = Self::default();
        fake.0.borrow_mut().responses = responses.iter().map(|r| r.to_vec()).collect();
        fake
    }

    fn get(&self, client: &HttpClient) -> Result<HttpResponse, HttpClientError> {
        client.get_with(self, self, "http://example.test/page")
    }

    fn ops(&self) -> Vec<Op> {
        self.0.borrow().ops.clone()
    }
}

impl Clock for Fake {
    fn now(&self) -> Duration {
        self.0.borrow().now
    }
}

impl Connector for Fake {
    fn connect(
        &self,
        host: &str,
        port: u16,
        options: &ConnectOptions,
    ) -> Result<Box<dyn Connection>, TcpError> {
        let mut script = self.0.borrow_mut();
        script.hosts.push((host.to_string(), port));
        script.options.push(options.clone());
        script.step(Op::Connect)?;
        script.requests.push(Vec::new());
        Ok(Box::new(Stream {
            script: self.0.clone(),
            input: script.responses.pop_front().unwrap_or_default().into(),
        }))
    }
}

struct Stream {
    script: Rc<RefCell<Script>>,
    input: VecDeque<u8>,
}

impl Connection for Stream {
    fn write_all(&mut self, data: &[u8]) -> Result<(), TcpError> {
        let mut script = self.script.borrow_mut();
        script.step(Op::Write)?;
        script.requests.last_mut().unwrap().extend_from_slice(data);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), TcpError> {
        self.script.borrow_mut().step(Op::Flush)
    }

    fn read_chunk(&mut self, max_bytes: usize) -> Result<Vec<u8>, TcpError> {
        let mut script = self.script.borrow_mut();
        script.step(Op::Read)?;
        script.requested_reads.push(max_bytes);
        if script.overrun > 0 {
            return Ok(vec![b'x'; max_bytes + script.overrun]);
        }
        let cap = match script.segment {
            0 => usize::MAX,
            n => n,
        };
        let count = max_bytes.min(cap).min(self.input.len());
        Ok(self.input.drain(..count).collect())
    }
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }

    fn text(&mut self, alphabet: &[u8], max: usize) -> String {
        (0..self.below(max + 1))
            .map(|_| alphabet[self.below(alphabet.len())] as char)
            .collect()
    }
}

const OK: &[u8] = b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\nok";
const INTERIM: &[u8] = b"HTTP/1.1 103 Early Hints\r\nLink: </a.css>\r\n\r\n";

fn client() -> HttpClient {
    HttpClient::new()
}

fn fails_with(response: &[u8], client: &HttpClient) -> HttpClientError {
    Fake::serving(&[response]).get(client).unwrap_err()
}

// ── Interim responses (#23174) ───────────────────────────────────────────────

#[test]
fn interim_responses_are_skipped() {
    let continued = b"HTTP/1.1 100 Continue\r\n\r\n";
    for interim in [continued.to_vec(), INTERIM.to_vec(), [continued, INTERIM].concat()] {
        for segment in [0, 1] {
            let fake = Fake::serving(&[&[&interim[..], OK].concat()]);
            fake.0.borrow_mut().segment = segment;
            let response = fake.get(&client()).unwrap();
            assert_eq!(response.head.status, 200);
            assert_eq!(response.body, b"ok");
        }
    }
}

#[test]
fn interim_response_count_is_bounded() {
    for limit in [0, 1, DEFAULT_MAX_INTERIM_RESPONSES, MAX_INTERIM_LIMIT] {
        let client = HttpClient {
            max_interim_responses: limit,
            ..client()
        };
        for count in limit.saturating_sub(1)..=limit + 1 {
            let fake = Fake::serving(&[&[&INTERIM.repeat(count)[..], OK].concat()]);
            match fake.get(&client) {
                Ok(response) => assert!(count <= limit && response.body == b"ok"),
                Err(HttpClientError::TooManyInterimResponses { limit: got }) => {
                    assert!(count > limit && got == limit)
                }
                Err(other) => panic!("{other}"),
            }
        }
    }
}

#[test]
fn an_unrequested_protocol_switch_is_an_error() {
    let switch = b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: ws\r\n\r\nHTTP/1.0 200 OK\r\n\r\n";
    assert!(matches!(
        fails_with(switch, &client()),
        HttpClientError::UnsupportedProtocolSwitch
    ));
}

#[test]
fn interim_responses_do_not_reset_the_head_budget() {
    let response = [INTERIM, OK].concat();
    let heads = response.len() - 2;
    for (limit, fits) in [(heads - 1, false), (heads, true), (heads + 1, true)] {
        let client = HttpClient {
            max_head_bytes: limit,
            ..client()
        };
        match Fake::serving(&[&response]).get(&client) {
            Ok(_) => assert!(fits),
            Err(HttpClientError::ResponseHeadTooLarge { limit: got }) => {
                assert!(!fits && got == limit)
            }
            Err(other) => panic!("{other}"),
        }
    }
}

// ── Strict parsing ───────────────────────────────────────────────────────────

/// #23101 (in this client), CWE-444.
#[test]
fn content_length_must_be_digits_and_agree() {
    for headers in [
        "Content-Length: +2\r\n",
        "Content-Length: 2\r\nContent-Length: 5\r\n",
        "Content-Length: 2\r\ncontent-length: 02\r\n",
        "Content-Length: 2\r\nContent-Length: x\r\n",
    ] {
        let response = format!("HTTP/1.0 200 OK\r\n{headers}\r\nhello");
        assert!(matches!(
            fails_with(response.as_bytes(), &client()),
            HttpClientError::InvalidContentLength
        ));
    }
    // Also where the body is defined to be empty.
    for value in ["", "-1"] {
        let response = format!("HTTP/1.0 204 No Content\r\nContent-Length: {value}\r\n\r\n");
        assert!(matches!(
            fails_with(response.as_bytes(), &client()),
            HttpClientError::InvalidContentLength
        ));
    }
    let same = b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\nhello";
    assert_eq!(Fake::serving(&[same]).get(&client()).unwrap().body, b"he");
}

/// Every status value, and near misses of the status line.
#[test]
fn status_line_is_exact() {
    for status in 0..=999u32 {
        let response = format!("HTTP/1.1 {status:03} X\r\nContent-Length: 0\r\n\r\n");
        let got = Fake::serving(&[response.as_bytes(), OK]).get(&client());
        match status {
            101 => assert!(matches!(got, Err(HttpClientError::UnsupportedProtocolSwitch))),
            // Interim, and nothing follows on this connection.
            100..=199 => assert!(matches!(got, Err(HttpClientError::IncompleteResponseHead))),
            200..=599 => assert_eq!(u32::from(got.unwrap().head.status), status),
            _ => assert!(matches!(got, Err(HttpClientError::InvalidStatusLine))),
        }
    }
    for line in [
        "HTTP/9.9 200 OK",
        "HTTP/2.0 200 OK",
        "HTTP/1.10 200 OK",
        "HTTP/1.0 7 OK",
        "HTTP/1.0 0200 OK",
        "HTTP/1.0 +200 OK",
        "HTTP/1.0 65535",
        "HTTP/1.0  200 OK",
        "HTTP/1.0\t200",
    ] {
        let response = format!("{line}\r\nContent-Length: 0\r\n\r\n");
        assert!(
            matches!(
                fails_with(response.as_bytes(), &client()),
                HttpClientError::InvalidStatusLine
            ),
            "{line}"
        );
    }
    for line in ["HTTP/1.0 200", "HTTP/1.1 200 ", "HTTP/1.7 204 x y"] {
        let response = format!("{line}\nContent-Length: 0\n\n");
        assert!(Fake::serving(&[response.as_bytes()]).get(&client()).is_ok(), "{line}");
    }
}

// ── Limits ───────────────────────────────────────────────────────────────────

#[test]
fn head_limit_is_exact_however_the_head_arrives() {
    let head = OK.len() - 2;
    for segment in [0, 1, 7] {
        for (limit, fits) in [(head - 1, false), (head, true), (head + 1, true)] {
            let fake = Fake::serving(&[OK]);
            fake.0.borrow_mut().segment = segment;
            let client = HttpClient {
                max_head_bytes: limit,
                ..client()
            };
            assert_eq!(fake.get(&client).is_ok(), fits, "{segment} {limit}");
        }
    }
}

#[test]
fn declared_length_limit_is_exact() {
    for segment in [0, 1] {
        for (limit, fits) in [(1, false), (2, true), (3, true)] {
            let fake = Fake::serving(&[OK]);
            fake.0.borrow_mut().segment = segment;
            let client = HttpClient {
                max_body_bytes: limit,
                ..client()
            };
            assert_eq!(fake.get(&client).is_ok(), fits);
        }
    }
}

/// CWE-789: a declared length buys no memory; reads stay 8 KiB.
#[test]
fn a_huge_declared_length_is_not_preallocated() {
    let response = b"HTTP/1.0 200 OK\r\nContent-Length: 60000000\r\n\r\nabc";
    let fake = Fake::serving(&[response]);
    let error = fake.get(&client()).unwrap_err();
    assert!(matches!(
        error,
        HttpClientError::Tcp(TcpError::UnexpectedEof {
            expected: 60_000_000,
            received: 3
        })
    ));
    assert!(fake.0.borrow().requested_reads.iter().all(|&n| n <= 8192));
}

#[test]
fn a_transport_that_returns_too_much_is_refused() {
    let fake = Fake::serving(&[OK]);
    fake.0.borrow_mut().overrun = 1;
    assert!(matches!(
        fake.get(&client()),
        Err(HttpClientError::TransportOverrun {
            requested: 8192,
            returned: 8193
        })
    ));
}

/// Each public field at its bounds. A refused configuration does not connect.
#[test]
fn configuration_limits_are_exact() {
    type Set = fn(&mut HttpClient, u64);
    let hour = MAX_TIMEOUT.as_millis() as u64;
    let cases: [(&str, Set, u64, u64); 10] = [
        ("max_redirects", |c, v| c.max_redirects = v as usize, 0, MAX_REDIRECT_LIMIT as u64),
        ("max_head_bytes", |c, v| c.max_head_bytes = v as usize, 1, MAX_HEAD_LIMIT as u64),
        ("max_body_bytes", |c, v| c.max_body_bytes = v as usize, 0, MAX_BODY_LIMIT as u64),
        (
            "max_interim_responses",
            |c, v| c.max_interim_responses = v as usize,
            0,
            MAX_INTERIM_LIMIT as u64,
        ),
        ("user_agent", |c, v| c.user_agent = "a".repeat(v as usize), 0, MAX_USER_AGENT_BYTES as u64),
        ("total_timeout", |c, v| c.total_timeout = Duration::from_millis(v), 1, hour),
        (
            "connect_timeout",
            |c, v| c.connect_options.connect_timeout = Duration::from_millis(v),
            1,
            hour,
        ),
        (
            "read_timeout",
            |c, v| c.connect_options.read_timeout = Some(Duration::from_millis(v)),
            1,
            hour,
        ),
        (
            "write_timeout",
            |c, v| c.connect_options.write_timeout = Some(Duration::from_millis(v)),
            1,
            hour,
        ),
        ("buffer_size", |c, v| c.connect_options.buffer_size = v as usize, 1, MAX_BUFFER_SIZE as u64),
    ];
    for (name, set, min, max) in cases {
        let below = min.checked_sub(1);
        for value in below.into_iter().chain([min, min + 1, max - 1, max, max + 1]) {
            let mut client = client();
            set(&mut client, value);
            let accepted = (min..=max).contains(&value);
            match client.validate() {
                Ok(()) => assert!(accepted, "{name} {value}"),
                Err(HttpClientError::InvalidConfig { field }) => {
                    assert!(!accepted && field == name, "{name} {value}: {field}");
                    let fake = Fake::serving(&[OK]);
                    assert!(fake.get(&client).is_err());
                    assert_eq!(fake.ops(), []);
                }
                Err(other) => panic!("{other}"),
            }
        }
    }
    for field in ["read_timeout", "write_timeout"] {
        let mut client = client();
        match field {
            "read_timeout" => client.connect_options.read_timeout = None,
            _ => client.connect_options.write_timeout = None,
        }
        assert!(client.validate().is_err(), "{field}");
    }
}

#[test]
fn url_length_limit_is_exact_for_callers_and_redirects() {
    let prefix = "http://example.test/";
    for (length, fits) in [
        (MAX_URL_BYTES - 1, true),
        (MAX_URL_BYTES, true),
        (MAX_URL_BYTES + 1, false),
    ] {
        let url = format!("{prefix}{}", "a".repeat(length - prefix.len()));
        let fake = Fake::serving(&[OK]);
        let got = client().get_with(&fake, &fake, &url);
        assert_eq!(got.is_ok(), fits);
        if !fits {
            assert!(matches!(got, Err(HttpClientError::UrlTooLong { limit: MAX_URL_BYTES })));
        }
    }
    let mut roomy = client();
    roomy.max_head_bytes = MAX_HEAD_LIMIT;
    let location = "a".repeat(MAX_URL_BYTES + 1);
    let redirect = format!("HTTP/1.0 302 Found\r\nLocation: /{location}\r\n\r\n");
    assert!(matches!(
        fails_with(redirect.as_bytes(), &roomy),
        HttpClientError::UrlTooLong { .. }
    ));
}

/// The limit is on the URL a redirect resolves to, not only on the
/// `Location` text: a short relative reference against a long base can pass it.
#[test]
fn url_length_limit_applies_to_the_resolved_url() {
    let base = format!("http://example.test/{}/", "a".repeat(40_000));
    let mut roomy = client();
    roomy.max_head_bytes = MAX_HEAD_LIMIT;
    for (length, fits) in [
        (MAX_URL_BYTES - 1, true),
        (MAX_URL_BYTES, true),
        (MAX_URL_BYTES + 1, false),
    ] {
        let location = "b".repeat(length - base.len());
        let redirect = format!("HTTP/1.0 302 Found\r\nLocation: {location}\r\n\r\n");
        let fake = Fake::serving(&[redirect.as_bytes(), OK]);
        match roomy.get_with(&fake, &fake, &base) {
            Ok(response) => {
                assert!(fits);
                assert_eq!(response.final_url.len(), length);
            }
            Err(error) => {
                assert!(!fits);
                assert!(matches!(error, HttpClientError::UrlTooLong { limit: MAX_URL_BYTES }));
                assert_eq!(fake.0.borrow().requests.len(), 1);
            }
        }
    }
}

/// A fragment is never sent, but it is handed back in `final_url`. C0 controls
/// and DEL are refused there, from a redirect or from the caller, before the
/// request is made. CWE-20, CWE-117.
#[test]
fn a_fragment_with_control_characters_is_refused() {
    for control in (0u8..0x20).chain([0x7f]).map(char::from) {
        // CR and LF are the head's own line breaks.
        if control != '\r' && control != '\n' {
            let redirect =
                format!("HTTP/1.0 302 Found\r\nLocation: /next#a{control}b\r\n\r\n");
            let fake = Fake::serving(&[redirect.as_bytes(), OK]);
            let got = client().get_with(&fake, &fake, "http://example.test/");
            assert!(
                matches!(got, Err(HttpClientError::InvalidRequestTarget)),
                "{control:?}: {got:?}"
            );
            assert_eq!(fake.0.borrow().requests.len(), 1);
        }
        let fake = Fake::serving(&[OK]);
        let url = format!("http://example.test/#a{control}b");
        let got = client().get_with(&fake, &fake, &url);
        assert!(matches!(got, Err(HttpClientError::InvalidRequestTarget)), "{control:?}");
        assert!(fake.0.borrow().requests.is_empty());
    }
    let fake = Fake::serving(&[OK]);
    let url = "http://example.test/#a b%00~\u{e9}";
    let response = client().get_with(&fake, &fake, url).unwrap();
    assert_eq!(response.final_url, url);
}

// ── Deadline (#23098) ────────────────────────────────────────────────────────

/// One byte every 29 s stays inside a 30 s read timeout; the overall deadline
/// still ends the call, in the head and in either kind of body.
#[test]
fn a_trickling_server_meets_the_deadline() {
    let long = "x".repeat(200);
    for response in [
        format!("HTTP/1.0 200 OK\r\nX-Slow: {long}\r\n\r\n"),
        format!("HTTP/1.0 200 OK\r\nContent-Length: 200\r\n\r\n{long}"),
        format!("HTTP/1.0 200 OK\r\n\r\n{long}"),
    ] {
        let fake = Fake::serving(&[response.as_bytes()]);
        fake.0.borrow_mut().segment = 1;
        fake.0.borrow_mut().tick = Duration::from_secs(29);
        assert!(matches!(
            fake.get(&client()),
            Err(HttpClientError::DeadlineExceeded {
                limit: DEFAULT_TOTAL_TIMEOUT
            })
        ));
        assert_eq!(fake.0.borrow().now, Duration::from_secs(11 * 29));
    }
}

/// The deadline is checked before every operation, redirects included, and
/// socket timeouts are cut to the time left.
#[test]
fn every_operation_respects_the_deadline() {
    let redirect = b"HTTP/1.0 302 Found\r\nLocation: /next\r\nContent-Length: 1\r\n\r\nz";
    let post = |fake: &Fake, budget: u64| {
        let client = HttpClient {
            total_timeout: Duration::from_secs(budget),
            ..client()
        };
        client.post_form_with(fake, fake, "http://example.test/", b"q=1")
    };
    let serve = || {
        let fake = Fake::serving(&[redirect, OK]);
        fake.0.borrow_mut().tick = Duration::from_secs(1);
        fake.0.borrow_mut().segment = 16;
        fake
    };
    let clean = serve();
    post(&clean, 1000).unwrap();
    let total = clean.ops().len() as u64;
    for budget in 1..total {
        let fake = serve();
        assert!(matches!(
            post(&fake, budget),
            Err(HttpClientError::DeadlineExceeded { .. })
        ));
        assert_eq!(fake.ops().len() as u64, budget, "one operation per second");
        for options in &fake.0.borrow().options {
            let cap = Duration::from_secs(budget.min(30));
            assert!(options.connect_timeout <= cap);
            assert!(options.read_timeout.unwrap() <= cap);
            assert!(options.write_timeout.unwrap() <= cap);
        }
    }
}

// ── Fault injection ──────────────────────────────────────────────────────────

const FAULTS: [fn() -> TcpError; 8] = [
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

/// Every fault at every operation (connect, each write, flush, each read in
/// head and body) of GET and POST, direct and through a redirect.
#[test]
fn every_fault_at_every_operation_is_reported_and_final() {
    let redirect: &[u8] = b"HTTP/1.0 301 Moved\r\nLocation: /n\r\nContent-Length: 1\r\n\r\nz";
    let eof_body: &[u8] = b"HTTP/1.0 200 OK\r\n\r\nbody";
    for responses in [vec![OK], vec![eof_body], vec![redirect, OK], vec![redirect, eof_body]] {
        for post in [false, true] {
            let run = |fake: &Fake| {
                let url = "http://example.test/";
                if post {
                    client().post_form_with(fake, fake, url, b"x=1")
                } else {
                    client().get_with(fake, fake, url)
                }
            };
            let serve = || {
                let fake = Fake::serving(&responses);
                // Short reads put faults mid-headers and mid-body.
                fake.0.borrow_mut().segment = 5;
                fake
            };
            let clean = serve();
            run(&clean).unwrap();
            for at in 0..clean.ops().len() {
                for fault in FAULTS {
                    let fake = serve();
                    fake.0.borrow_mut().fault = Some((at, fault));
                    let Err(HttpClientError::Tcp(got)) = run(&fake) else {
                        panic!("operation {at} did not fail");
                    };
                    assert_eq!(got.to_string(), fault().to_string());
                    assert_eq!(fake.ops().len(), at + 1);
                }
            }
        }
    }
}

#[test]
fn one_byte_reads_change_nothing() {
    let fake = Fake::serving(&[OK]);
    fake.0.borrow_mut().segment = 1;
    assert_eq!(fake.get(&client()).unwrap().body, b"ok");
    assert_eq!(fake.0.borrow().requested_reads.len(), OK.len());
}

#[test]
fn end_of_stream_anywhere_before_the_end_of_the_head_is_incomplete() {
    for len in 0..OK.len() - 2 {
        assert!(matches!(
            fails_with(&OK[..len], &client()),
            HttpClientError::IncompleteResponseHead
        ));
    }
}

/// The connector sees every hop, so it can refuse a destination.
#[test]
fn a_connector_can_refuse_a_redirect_target() {
    struct PublicOnly(Fake);
    impl Connector for PublicOnly {
        fn connect(
            &self,
            host: &str,
            port: u16,
            options: &ConnectOptions,
        ) -> Result<Box<dyn Connection>, TcpError> {
            if host == "127.0.0.1" {
                return Err(TcpError::ConnectionRefused { addr: host.into() });
            }
            self.0.connect(host, port, options)
        }
    }
    let redirect = b"HTTP/1.0 302 Found\r\nLocation: http://127.0.0.1/admin\r\n\r\n";
    let fake = Fake::serving(&[redirect, OK]);
    let error = client()
        .get_with(&PublicOnly(fake.clone()), &fake, "http://example.test/")
        .unwrap_err();
    assert!(matches!(error, HttpClientError::Tcp(_)));
    assert_eq!(fake.0.borrow().hosts.len(), 1);
}

// ── Properties and fuzz ──────────────────────────────────────────────────────

/// Property: the headers a server sends come back in order with their values,
/// and the body is exact, for any names, values, framing and segmentation.
#[test]
fn headers_and_body_round_trip() {
    const NAME: &[u8] = b"abcdefXYZ019-_";
    const VALUE: &[u8] = b"abc XYZ012:;,=\"/\t";
    let mut rng = Rng(0x1234_5678_9abc_def1);
    for case in 0..500 {
        let mut sent = Vec::new();
        for _ in 0..rng.below(12) {
            let name = format!("X{}", rng.text(NAME, 12));
            let value = rng.text(VALUE, 30).trim_matches([' ', '\t']).to_string();
            sent.push((name, value));
        }
        let body = rng.text(VALUE, 300);
        if case % 2 == 0 {
            sent.push(("Content-Length".into(), body.len().to_string()));
        }
        let end = if case % 3 == 0 { "\n" } else { "\r\n" };
        let mut response = format!("HTTP/1.1 200 OK{end}");
        for (name, value) in &sent {
            response.push_str(&format!("{name}: {value}{end}"));
        }
        response.push_str(end);
        response.push_str(&body);
        let fake = Fake::serving(&[response.as_bytes()]);
        fake.0.borrow_mut().segment = rng.below(64);

        let got = fake.get(&client()).unwrap();

        let headers: Vec<_> = got
            .head
            .headers
            .into_iter()
            .map(|h| (h.name, h.value))
            .collect();
        assert_eq!(headers, sent, "case {case}");
        assert_eq!(got.body, body.as_bytes(), "case {case}");
    }
}

/// The request is exactly the five or seven lines we build, with no control
/// byte from any input (CWE-93, CWE-113).
fn assert_clean_request(request: &[u8], body: &[u8]) {
    let head = request.strip_suffix(body).expect("body last");
    let text = std::str::from_utf8(head).expect("ASCII head");
    let lines: Vec<&str> = text.strip_suffix("\r\n\r\n").unwrap().split("\r\n").collect();
    let names: Vec<&str> = lines[1..]
        .iter()
        .map(|line| line.split(':').next().unwrap())
        .collect();
    let get = ["Host", "User-Agent", "Accept", "Connection"];
    let post = ["Host", "User-Agent", "Accept", "Content-Type", "Content-Length", "Connection"];
    assert!(names == get || names == post, "{names:?}");
    assert_eq!(lines[0].split(' ').count(), 3, "{:?}", lines[0]);
    for line in lines {
        assert!(line.bytes().all(|b| (b' '..=b'~').contains(&b)), "{line:?}");
    }
}

/// Seeded fuzz of the caller's inputs and the redirect target: URL,
/// `Location`, user agent and body. CWE-20, CWE-93, CWE-113.
#[test]
fn hostile_urls_locations_and_agents_never_inject() {
    const PIECES: [&str; 24] = [
        "http://", "https://", "//", "/", "..", ".", "?", "#", "@", ":", "80", "65536", " ",
        "\r\n", "\n", "\0", "a", "host", "[", "]", "%0d", "é", "\t", "Evil: 1",
    ];
    let mut rng = Rng(0xfeed_beef_cafe_f00d);
    let piece = |rng: &mut Rng| -> String {
        (0..rng.below(8))
            .map(|_| PIECES[rng.below(PIECES.len())])
            .collect()
    };
    let mut requests = 0;
    for _ in 0..6000 {
        let url = format!("http://h{}", piece(&mut rng));
        let location = piece(&mut rng);
        let redirect = format!("HTTP/1.0 302 Found\r\nLocation: {location}\r\n\r\n");
        let fake = Fake::serving(&[redirect.as_bytes(), OK]);
        let mut client = client();
        if rng.below(3) == 0 {
            client.user_agent = piece(&mut rng);
        }
        let body = piece(&mut rng).into_bytes();
        let post = rng.below(2) == 0;
        let _ = if post {
            client.post_form_with(&fake, &fake, &url, &body)
        } else {
            client.get_with(&fake, &fake, &url)
        };
        for (i, request) in fake.0.borrow().requests.iter().enumerate() {
            let sent_body = if post && i == 0 { &body[..] } else { b"" };
            assert_clean_request(request, sent_body);
            requests += 1;
        }
    }
    assert!(requests > 1000, "fuzz must reach the wire: {requests}");
}

/// Seeded fuzz of framing edge cases: lengths, statuses, chunk markers and
/// interim chains. Never a panic, never more than the body limit.
#[test]
fn hostile_framing_never_exceeds_limits() {
    const PIECES: [&str; 26] = [
        "HTTP/1.1 ", "HTTP/1.0 ", "200", "100", "101", "204", "302", " OK", "\r\n", "\n",
        "Content-Length: ", "Transfer-Encoding: ", "chunked", "Location: ", "/x", "0", "5",
        "18446744073709551616", "ffffffffffffffff\r\n", "+", "-", ",", ":", " ", "body", "\u{80}",
    ];
    let mut rng = Rng(0x0bad_c0de_1234_5678);
    let mut accepted = 0;
    for _ in 0..20_000 {
        let mut response = if rng.below(2) == 0 {
            String::new()
        } else {
            "HTTP/1.1 200 OK\r\n".to_string()
        };
        for _ in 0..rng.below(14) {
            response.push_str(PIECES[rng.below(PIECES.len())]);
        }
        let fake = Fake::serving(&[response.as_bytes(), OK]);
        fake.0.borrow_mut().segment = rng.below(9);
        let client = HttpClient {
            max_head_bytes: 128,
            max_body_bytes: 8,
            max_redirects: 1,
            max_interim_responses: 2,
            ..client()
        };
        if let Ok(result) = fake.get(&client) {
            assert!(result.body.len() <= 8);
            assert!((200..600).contains(&result.head.status));
            accepted += 1;
        }
    }
    assert!(accepted > 100, "fuzz must reach the success path: {accepted}");
}

#[test]
fn new_errors_describe_themselves() {
    use HttpClientError as E;
    for (error, message) in [
        (E::InvalidConfig { field: "x" }, "setting x is out of range"),
        (E::UrlTooLong { limit: 3 }, "URL exceeds 3 bytes"),
        (E::InvalidStatusLine, "status line"),
        (E::InvalidContentLength, "Content-Length"),
        (E::UnsupportedProtocolSwitch, "switched protocols"),
        (E::TooManyInterimResponses { limit: 2 }, "more than 2 interim"),
        (
            E::TransportOverrun {
                requested: 1,
                returned: 2,
            },
            "returned 2 bytes for a 1-byte read",
        ),
        (
            E::DeadlineExceeded {
                limit: Duration::from_secs(2),
            },
            "2s deadline",
        ),
    ] {
        assert!(error.to_string().contains(message), "{error}");
    }
}

/// The system clock only goes forward.
#[test]
fn system_clock_is_monotonic() {
    let clock = SystemClock::default();
    let first = clock.now();
    assert!(clock.now() >= first);
}
