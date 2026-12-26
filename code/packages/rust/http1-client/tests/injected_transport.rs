//! `HttpClient` against a fake transport: no sockets, no clocks, no threads.
//!
//! The fake plays the server side of one connection per response. It records
//! every operation the client performs, can cut the stream into pieces of any
//! size, and can fail at any chosen operation. That covers three things the
//! loopback tests cannot do deterministically: the order of operations,
//! transport faults, and hostile or oddly segmented response bytes.

use http1_client::{Connection, Connector, HttpClient, HttpClientError};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::error::Error as _;
use std::rc::Rc;
use tcp_client::{ConnectOptions, TcpError};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    Connect(String, u16),
    Write(Vec<u8>),
    Flush,
    Read,
}

#[derive(Default)]
struct Script {
    events: Vec<Event>,
    responses: VecDeque<Vec<u8>>,
    /// Zero-based index of the operation that fails.
    fail_at: Option<usize>,
    /// Largest number of bytes one `read_chunk` hands out; 0 means no cap.
    segment: usize,
}

impl Script {
    fn record(&mut self, event: Event) -> Result<(), TcpError> {
        self.events.push(event);
        if self.fail_at == Some(self.events.len() - 1) {
            return Err(TcpError::ConnectionReset);
        }
        Ok(())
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

    fn events(&self) -> Vec<Event> {
        self.0.borrow().events.clone()
    }

    fn connections(&self) -> usize {
        self.events()
            .iter()
            .filter(|event| matches!(event, Event::Connect(..)))
            .count()
    }
}

impl Connector for Fake {
    fn connect(
        &self,
        host: &str,
        port: u16,
        _options: &ConnectOptions,
    ) -> Result<Box<dyn Connection>, TcpError> {
        let mut script = self.0.borrow_mut();
        script.record(Event::Connect(host.to_string(), port))?;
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
        self.script.borrow_mut().record(Event::Write(data.to_vec()))
    }

    fn flush(&mut self) -> Result<(), TcpError> {
        self.script.borrow_mut().record(Event::Flush)
    }

    fn read_until_limit(&mut self, delimiter: u8, max_bytes: usize) -> Result<Vec<u8>, TcpError> {
        self.script.borrow_mut().record(Event::Read)?;
        let end = self
            .input
            .iter()
            .position(|byte| *byte == delimiter)
            .map_or(self.input.len(), |index| index + 1);
        if end > max_bytes {
            return Err(TcpError::ReadLimitExceeded { limit: max_bytes });
        }
        Ok(self.input.drain(..end).collect())
    }

    fn read_exact(&mut self, n: usize) -> Result<Vec<u8>, TcpError> {
        self.script.borrow_mut().record(Event::Read)?;
        if n > self.input.len() {
            return Err(TcpError::UnexpectedEof {
                expected: n,
                received: self.input.len(),
            });
        }
        Ok(self.input.drain(..n).collect())
    }

    fn read_chunk(&mut self, max_bytes: usize) -> Result<Vec<u8>, TcpError> {
        let mut script = self.script.borrow_mut();
        script.record(Event::Read)?;
        let cap = if script.segment == 0 {
            usize::MAX
        } else {
            script.segment
        };
        let count = max_bytes.min(cap).min(self.input.len());
        Ok(self.input.drain(..count).collect())
    }
}

const URL: &str = "http://example.test/page";

/// A small seeded generator (xorshift64), so every run sees the same cases.
struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.below(256) as u8).collect()
    }
}

fn response(headers: &str, body: &[u8]) -> Vec<u8> {
    let mut bytes = format!("HTTP/1.0 200 OK\r\n{headers}\r\n").into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

/// The request is written, then flushed, and only then is anything read; the
/// client writes nothing more afterwards. `Connection` has no shutdown, so
/// this order is the whole of what the client does with the write half.
#[test]
fn writes_the_request_then_flushes_before_reading() {
    let fake = Fake::serving(&[&response("Content-Length: 2\r\n", b"ok")]);

    let result = HttpClient::new()
        .post_form_with(&fake, "http://example.test:8080/submit?a=1", b"q=1")
        .unwrap();

    assert_eq!(result.body, b"ok");
    let events = fake.events();
    assert_eq!(events[0], Event::Connect("example.test".into(), 8080));
    let Event::Write(head) = &events[1] else {
        panic!("expected the request head, got {:?}", events[1]);
    };
    let head = String::from_utf8(head.clone()).unwrap();
    assert!(head.starts_with("POST /submit?a=1 HTTP/1.0\r\nHost: example.test:8080\r\n"));
    assert!(head.ends_with("Connection: close\r\n\r\n"));
    assert_eq!(events[2], Event::Write(b"q=1".to_vec()));
    assert_eq!(events[3], Event::Flush);
    assert!(events[4..].iter().all(|event| *event == Event::Read));
}

#[test]
fn defaults_the_path_and_omits_the_default_port() {
    for url in ["http://example.test", "http://example.test:80"] {
        let fake = Fake::serving(&[&response("Content-Length: 0\r\n", b"")]);
        HttpClient::new().get_with(&fake, url).unwrap();
        assert_eq!(fake.events()[0], Event::Connect("example.test".into(), 80));
        let Event::Write(head) = &fake.events()[1] else {
            panic!("expected the request head");
        };
        assert!(head.starts_with(b"GET / HTTP/1.0\r\nHost: example.test\r\n"));
    }
}

/// Fail each operation of an exchange in turn: the client reports the
/// transport error and performs nothing further.
#[test]
fn every_transport_fault_is_reported_and_stops_the_exchange() {
    for framing in ["Content-Length: 4\r\n", ""] {
        let bytes = response(framing, b"body");
        let clean = Fake::serving(&[&bytes]);
        HttpClient::new()
            .post_form_with(&clean, URL, b"x=1")
            .unwrap();
        let operations = clean.events().len();

        for fail_at in 0..operations {
            let fake = Fake::serving(&[&bytes]);
            fake.0.borrow_mut().fail_at = Some(fail_at);

            let error = HttpClient::new()
                .post_form_with(&fake, URL, b"x=1")
                .unwrap_err();

            assert!(
                matches!(error, HttpClientError::Tcp(TcpError::ConnectionReset)),
                "operation {fail_at}: {error}"
            );
            assert_eq!(fake.events().len(), fail_at + 1);
        }
    }
}

/// Property: how the stream is cut into pieces never changes the result, for
/// either framing and for arbitrary body bytes.
#[test]
fn body_is_independent_of_segmentation() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for case in 0..300 {
        let length = rng.below(20_000);
        let body = rng.bytes(length);
        let framing = if case % 2 == 0 {
            format!("Content-Length: {length}\r\n")
        } else {
            String::new()
        };
        let fake = Fake::serving(&[&response(&framing, &body)]);
        fake.0.borrow_mut().segment = 1 + rng.below(9_000);

        let result = HttpClient::new().get_with(&fake, URL).unwrap();

        assert_eq!(result.body, body, "case {case}");
    }
}

/// Exhaustive check of the end-of-stream size bound over a small domain: the
/// body is accepted whole exactly when it fits, whatever the segmentation.
#[test]
fn eof_body_limit_is_exact() {
    for limit in 0..8 {
        for length in 0..11 {
            for segment in 1..6 {
                let body = vec![b'a'; length];
                let fake = Fake::serving(&[&response("", &body)]);
                fake.0.borrow_mut().segment = segment;
                let client = HttpClient {
                    max_body_bytes: limit,
                    ..HttpClient::new()
                };

                match client.get_with(&fake, URL) {
                    Ok(result) => {
                        assert!(length <= limit);
                        assert_eq!(result.body, body);
                    }
                    Err(HttpClientError::ResponseBodyTooLarge { .. }) => {
                        assert!(length > limit)
                    }
                    Err(other) => panic!("unexpected error: {other}"),
                }
            }
        }
    }
}

/// Hostile responses. Each must be refused, without panicking.
#[test]
fn refuses_the_hostile_corpus() {
    let long_line = [b"HTTP/1.0 200 ".as_slice(), &[b'a'; 70_000]].concat();
    let many_lines = [
        b"HTTP/1.0 200 OK\r\n".as_slice(),
        &b"X-Filler: 0123456789\r\n".repeat(4_000),
    ]
    .concat();
    let corpus: &[(&str, &[u8])] = &[
        ("CWE-20 empty stream", b""),
        ("CWE-20 no status line", b"\r\n\r\n"),
        ("CWE-20 garbage status line", b"garbage\r\n\r\n"),
        ("CWE-20 non-numeric status", b"HTTP/1.0 abc OK\r\n\r\n"),
        ("CWE-20 non-UTF-8 status line", b"HTTP/1.0 200 \xff\r\n\r\n"),
        (
            "CWE-20 header without colon",
            b"HTTP/1.0 200 OK\r\nbroken\r\n\r\n",
        ),
        (
            "CWE-20 non-numeric length",
            b"HTTP/1.0 200 OK\r\nContent-Length: x\r\n\r\n",
        ),
        (
            "CWE-20 negative length",
            b"HTTP/1.0 200 OK\r\nContent-Length: -1\r\n\r\n",
        ),
        (
            "CWE-190 length overflows usize",
            b"HTTP/1.0 200 OK\r\nContent-Length: 99999999999999999999999999\r\n\r\n",
        ),
        (
            "CWE-789 enormous declared length",
            b"HTTP/1.0 200 OK\r\nContent-Length: 4294967295\r\n\r\n",
        ),
        (
            "CWE-130 body shorter than declared",
            b"HTTP/1.0 200 OK\r\nContent-Length: 9\r\n\r\nabc",
        ),
        ("CWE-400 unterminated long line", &long_line),
        ("CWE-400 unterminated header block", &many_lines),
    ];

    for (label, bytes) in corpus {
        let fake = Fake::serving(&[bytes]);
        assert!(
            HttpClient::new().get_with(&fake, URL).is_err(),
            "accepted {label}"
        );
    }
}

/// Seeded fuzzing of the response bytes: whatever arrives, the client returns
/// (no panic) and never hands back more than the configured body bound.
#[test]
fn survives_mutated_responses() {
    let seeds = [
        response("Content-Length: 4\r\n", b"body"),
        response("Content-Type: text/html\r\n", b"body"),
        b"HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\n\r\n".to_vec(),
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n".to_vec(),
    ];
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    for case in 0..5_000 {
        let mut bytes = seeds[case % seeds.len()].clone();
        for _ in 0..1 + rng.below(6) {
            let at = rng.below(bytes.len().max(1)).min(bytes.len());
            match rng.below(3) {
                0 => bytes.insert(at, rng.below(256) as u8),
                1 => bytes.truncate(at),
                _ if at < bytes.len() => bytes[at] = rng.below(256) as u8,
                _ => {}
            }
        }
        let fake = Fake::serving(&[&bytes]);
        fake.0.borrow_mut().segment = 1 + rng.below(16);
        let client = HttpClient {
            max_head_bytes: 256,
            max_body_bytes: 8,
            max_redirects: 1,
            ..HttpClient::new()
        };

        if let Ok(result) = client.get_with(&fake, URL) {
            assert!(result.body.len() <= 8, "case {case}");
        }
    }
}

#[test]
fn bodyless_and_non_redirect_responses_are_returned_as_they_are() {
    for bytes in [
        b"HTTP/1.0 204 No Content\r\n\r\n".as_slice(),
        b"HTTP/1.0 302 Found\r\nContent-Length: 0\r\n\r\n",
        b"HTTP/1.0 201 Created\r\nLocation: /made\r\nContent-Length: 0\r\n\r\n",
    ] {
        let fake = Fake::serving(&[bytes]);
        let result = HttpClient::new().get_with(&fake, URL).unwrap();
        assert!(result.body.is_empty());
        assert_eq!(fake.connections(), 1);
    }
}

/// Property: an endless redirect opens exactly `max_redirects + 1`
/// connections.
#[test]
fn redirects_open_a_bounded_number_of_connections() {
    let redirect = b"HTTP/1.0 301 Moved\r\nLocation: /again\r\nContent-Length: 0\r\n\r\n";
    for limit in 0..8 {
        let fake = Fake::serving(&[redirect.as_slice(); 16]);
        let client = HttpClient {
            max_redirects: limit,
            ..HttpClient::new()
        };

        let error = client.get_with(&fake, URL).unwrap_err();

        assert!(matches!(error, HttpClientError::TooManyRedirects { .. }));
        assert_eq!(fake.connections(), limit + 1);
    }
}

/// The convenience entry points use TCP. These inputs are refused before any
/// connection is attempted.
#[test]
fn convenience_entry_points_validate_before_connecting() {
    assert!(matches!(
        http1_client::get("ftp://example.test/"),
        Err(HttpClientError::UnsupportedScheme(_))
    ));
    assert!(matches!(
        HttpClient::new().post_form("not a url", b""),
        Err(HttpClientError::Url(_))
    ));
}

#[test]
fn errors_describe_themselves_and_expose_their_source() {
    let fake = Fake::serving(&[b"garbage\r\n\r\n"]);
    let http = HttpClient::new().get_with(&fake, URL).unwrap_err();
    assert!(http.to_string().starts_with("HTTP response error: "));
    assert!(http.source().is_some());

    let tcp = HttpClientError::Tcp(TcpError::BrokenPipe);
    assert!(tcp.to_string().starts_with("TCP error: "));
    assert!(tcp.source().is_some());

    let url = HttpClient::new().get_with(&fake, "not a url").unwrap_err();
    assert!(url.to_string().starts_with("URL error: "));

    use HttpClientError as E;
    let plain = [
        E::UnsupportedScheme("gopher".into()),
        E::UnsupportedCredentials,
        E::MissingHost,
        E::MissingPort,
        E::InvalidRequestTarget,
        E::InvalidHeaderValue { name: "Host" },
        E::IncompleteResponseHead,
        E::ResponseHeadTooLarge { limit: 1 },
        E::ResponseBodyTooLarge { limit: 1 },
        E::UnsupportedBodyFraming(http_core::BodyKind::Chunked),
        E::TooManyRedirects { limit: 1 },
    ];
    for error in plain {
        assert!(!error.to_string().is_empty());
        assert!(error.source().is_none());
    }
}
