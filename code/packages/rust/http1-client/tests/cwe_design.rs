//! Exploit tests for the classes this crate avoids by design (BR10 §3.8 gives
//! them no machine-checked exclusion, so each is attacked). The classes are in
//! `code/specs/http1-client.hardening.json`.

// Test code may panic; the library may not (BR10 §3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::panic_in_result_fn,
    clippy::unwrap_in_result,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division_remainder_used
)]

mod support;

use http1_client::*;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::{Barrier, Mutex};
use std::time::Duration;
use support::*;
use tcp_client::{ConnectOptions, TcpError};

fn redirect(target: &str, headers: &str) -> Vec<u8> {
    format!("HTTP/1.0 302 Found\r\nLocation: {target}\r\n{headers}\r\n").into_bytes()
}

// ── CWE-208 ──────────────────────────────────────────────────────────────────

/// A clock that only counts how often it is read.
#[derive(Default)]
struct CountingClock(Cell<usize>);

impl Clock for CountingClock {
    fn now(&self) -> Duration {
        self.0.set(self.0.get() + 1);
        Duration::ZERO
    }
}

/// Everything about one call that someone timing or watching it can count:
/// clock readings, transport operations, read sizes, request lengths and the
/// shape of the answer. Not CPU time, which this cannot see.
fn observed(url: &str, body: &[u8], responses: &[&[u8]]) -> String {
    let fake = Fake::serving(responses);
    let clock = CountingClock::default();
    let got = HttpClient::new().post_form_with(&fake, &clock, url, body);
    let shape = match got {
        Ok(response) => format!("ok {} {}", response.head.status, response.body.len()),
        Err(error) => format!("{error} {error:?}"),
    };
    let script = fake.0.borrow();
    let sent: Vec<usize> = script.requests.iter().map(Vec::len).collect();
    format!(
        "{shape} {} {:?} {:?} {sent:?}",
        clock.0.get(),
        script.ops,
        script.requested_reads
    )
}

/// Secrets of one length that differ from the first in the first byte, in the
/// last, and in all of them.
const SECRETS: [&str; 4] = ["hunter2-secret", "Xunter2-secret", "hunter2-secreX", "QQQQQQQQQQQQQQ"];

/// The client holds no secret to compare one against, so nothing countable
/// may depend on a secret's content: userinfo (given or redirected to), a
/// query, a POST body and a cookie from the server.
#[test]
fn cwe_208_what_can_be_counted_does_not_depend_on_a_secret() {
    let run = |secret: &str| {
        let cookie = response(&format!("Set-Cookie: k={secret}\r\n"), b"ok");
        let away = redirect(&format!("http://u:{secret}@other.test/"), "");
        [
            observed(&format!("http://u:{secret}@example.test/"), b"", &[OK]),
            observed(URL, b"", &[&away, OK]),
            observed(&format!("{URL}?token={secret}"), b"", &[OK]),
            observed(URL, secret.as_bytes(), &[OK]),
            observed(URL, b"", &[&cookie]),
        ]
    };
    let first = run(SECRETS[0]);
    for secret in SECRETS {
        assert_eq!(run(secret), first, "{secret}");
    }

    // Control: a check that stops at the first wrong byte, reading the same
    // clock as it goes, is told apart by this measure.
    let leaky = |guess: &str| {
        let clock = CountingClock::default();
        for (a, b) in guess.bytes().zip(SECRETS[0].bytes()) {
            clock.now();
            if a != b {
                break;
            }
        }
        clock.0.get()
    };
    assert_ne!(leaky(SECRETS[1]), leaky(SECRETS[2]));
}

// ── CWE-330 ──────────────────────────────────────────────────────────────────

/// Nothing on the wire comes from a random source, so there is no weak one to
/// guess: the bytes are the same whatever the seed moves (clock origin, how
/// responses are cut up, what the client did before) and on another thread.
#[test]
fn cwe_330_request_bytes_do_not_vary_between_runs() {
    let client = HttpClient::new();
    let wire = |seed: u64| {
        let mut rng = Rng(seed);
        let hop = redirect("/next", "");
        let earlier = Fake::serving(&[OK]);
        for _ in 0..rng.below(4) {
            let _ignored = earlier.get(&client);
        }
        let fake = Fake::serving(&[&hop, OK]);
        fake.0.borrow_mut().segment = 1 + rng.below(32);
        fake.0.borrow_mut().now = Duration::from_secs(rng.below(1 << 30) as u64);
        client
            .post_form_with(&fake, &fake, URL, b"a=1")
            .unwrap();
        let requests = fake.0.borrow().requests.clone();
        requests
    };
    let first = wire(1);
    assert_eq!(first.len(), 2);
    for seed in 2..64 {
        assert_eq!(wire(seed), first, "seed {seed}");
    }
    let elsewhere = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let fake = Fake::serving(&[&redirect("/next", ""), OK]);
                HttpClient::new()
                    .post_form_with(&fake, &fake, URL, b"a=1")
                    .unwrap();
                let requests = fake.0.borrow().requests.clone();
                requests
            })
            .join()
            .unwrap()
    });
    assert_eq!(elsewhere, first);

    // Control: a request carrying a seeded nonce does differ by seed.
    let nonce = |seed: u64| format!("X-Request-Id: {}\r\n", Rng(seed).below(1 << 30));
    assert_ne!(nonce(1), nonce(2));
}

// ── CWE-350 ──────────────────────────────────────────────────────────────────

/// A connector that resolves every host to a name of its choosing, as a
/// hostile resolver or reverse record would.
struct Resolving {
    peer: &'static str,
    fake: Fake,
    resolved: RefCell<BTreeMap<String, &'static str>>,
}

impl Connector for Resolving {
    fn connect(
        &self,
        host: &str,
        port: u16,
        options: &ConnectOptions,
    ) -> Result<Box<dyn Connection>, TcpError> {
        self.resolved.borrow_mut().insert(host.into(), self.peer);
        self.fake.connect(host, port, options)
    }
}

/// `Connector` has no way to report a peer name, and nothing the far end says
/// about itself is used: hosts, `Host`, redirects and `final_url` come from the
/// URLs alone.
#[test]
fn cwe_350_no_resolved_or_claimed_name_is_trusted() {
    let claims = "Via: 1.1 evil.test\r\nX-Peer-Name: evil.test\r\nContent-Location: http://evil.test/\r\n";
    let run = |peer: &'static str| {
        let hop = redirect("/next", claims);
        let away = redirect("http://other.test/last", claims);
        let connector = Resolving {
            peer,
            fake: Fake::serving(&[&hop, &away, OK]),
            resolved: RefCell::default(),
        };
        let got = HttpClient::new()
            .get_with(&connector, &connector.fake, URL)
            .unwrap();
        assert!(connector.resolved.borrow().values().all(|&name| name == peer));
        let script = connector.fake.0.borrow();
        (got.final_url, script.hosts.clone(), script.requests.clone())
    };
    let honest = run("example.test");
    for peer in ["evil.test", "127.0.0.1", "localhost", ""] {
        assert_eq!(run(peer), honest, "{peer}");
    }
    assert_eq!(honest.0, "http://other.test/last");
    let hosts: Vec<&str> = honest.1.iter().map(|(host, _)| host.as_str()).collect();
    assert_eq!(hosts, ["example.test", "example.test", "other.test"]);

    // Control: a `Host` built from the resolved name would have differed.
    let naive = |peer: &str| format!("Host: {peer}\r\n");
    assert_ne!(naive("example.test"), naive("evil.test"));
}

// ── CWE-345 ──────────────────────────────────────────────────────────────────

/// A first answer that asks to be kept, then partial and "not modified"
/// answers nobody asked for. Nothing is stored or spliced: every call goes to
/// the network with no conditional or range header and returns what arrived.
#[test]
fn cwe_345_no_earlier_body_stands_in_for_a_later_one() {
    let kept = response("Cache-Control: max-age=31536000\r\nETag: \"v1\"\r\n", b"old");
    let partial: &[u8] = b"HTTP/1.0 206 Partial Content\r\nContent-Range: bytes 0-2/9\r\n\r\nnew";
    let unchanged: &[u8] = b"HTTP/1.0 304 Not Modified\r\nETag: \"v1\"\r\n\r\n";
    let client = HttpClient::new();
    let fake = Fake::serving(&[&kept, partial, unchanged]);
    for (status, body) in [(200, &b"old"[..]), (206, b"new"), (304, b"")] {
        let got = fake.get(&client).unwrap();
        assert_eq!((got.head.status, got.body.as_slice()), (status, body));
    }
    let script = fake.0.borrow();
    assert_eq!(script.requests.len(), 3);
    for request in &script.requests {
        assert_eq!(request, &script.requests[0]);
        let text = String::from_utf8_lossy(request);
        assert!(!text.contains("If-") && !text.contains("Range:"), "{text}");
    }
    // Control: a cache that believes the 304 serves the old body.
    let mut cache = BTreeMap::from([(URL, b"old".to_vec())]);
    let serve = |status: u16, body: Vec<u8>, cache: &mut BTreeMap<&str, Vec<u8>>| match status {
        304 => cache[URL].clone(),
        _ => body,
    };
    assert_eq!(serve(304, Vec::new(), &mut cache), b"old");
}

// ── CWE-362 ──────────────────────────────────────────────────────────────────

/// Calls the same client again from inside its own connect.
struct Reentrant<'a> {
    client: &'a HttpClient,
    fake: Fake,
    inner: RefCell<Vec<u8>>,
}

impl Connector for Reentrant<'_> {
    fn connect(
        &self,
        host: &str,
        port: u16,
        options: &ConnectOptions,
    ) -> Result<Box<dyn Connection>, TcpError> {
        let other = Fake::serving(&[&response("", b"inner")]);
        let got = self.client.get_with(&other, &other, "http://inner.test/");
        *self.inner.borrow_mut() = got.unwrap().body;
        self.fake.connect(host, port, options)
    }
}

/// One client, many threads at once and a call inside a call: each exchange
/// keeps to its own host and body.
#[test]
fn cwe_362_concurrent_and_reentrant_calls_do_not_cross() {
    const THREADS: usize = 8;
    let client = HttpClient::new();
    let start = Barrier::new(THREADS);
    std::thread::scope(|scope| {
        for i in 0..THREADS {
            let (client, start) = (&client, &start);
            scope.spawn(move || {
                start.wait();
                for round in 0..50 {
                    let body = format!("{i}-{round}");
                    let fake = Fake::serving(&[&response("", body.as_bytes())]);
                    fake.0.borrow_mut().segment = 1;
                    let url = format!("http://h{i}.test/");
                    let got = client.get_with(&fake, &fake, &url).unwrap();
                    assert_eq!((got.body, got.final_url), (body.into_bytes(), url));
                }
            });
        }
    });
    let outer = Reentrant {
        client: &client,
        fake: Fake::serving(&[&response("", b"outer")]),
        inner: RefCell::default(),
    };
    let got = client.get_with(&outer, &outer.fake, URL).unwrap();
    assert_eq!(got.body, b"outer");
    assert_eq!(*outer.inner.borrow(), b"inner");

    // Control: with one scratch slot shared between calls, a fixed
    // interleaving hands one caller the other's value.
    let slot = Mutex::new("");
    let turn = Barrier::new(2);
    let read = std::thread::scope(|scope| {
        let first = scope.spawn(|| {
            *slot.lock().unwrap() = "first";
            turn.wait();
            turn.wait();
            *slot.lock().unwrap()
        });
        turn.wait();
        *slot.lock().unwrap() = "second";
        turn.wait();
        first.join().unwrap()
    });
    assert_eq!(read, "second");
}

// ── CWE-565 ──────────────────────────────────────────────────────────────────

/// Cookies planted by a redirect, for this host and for others, are never sent
/// back: not on the next hop and not on a later call. The caller sees them.
#[test]
fn cwe_565_a_planted_cookie_is_never_sent_back() {
    let planted = "Set-Cookie: sid=evil; Domain=test\r\nSet-Cookie: __Host-a=b\r\n";
    let hop = redirect("/next", planted);
    let last = response(planted, b"ok");
    let client = HttpClient::new();
    let fake = Fake::serving(&[&hop, &last, &last]);
    let got = fake.get(&client).unwrap();
    assert_eq!(got.head.header("Set-Cookie"), Some("sid=evil; Domain=test"));
    fake.get(&client).unwrap();
    let script = fake.0.borrow();
    assert_eq!(script.requests.len(), 3);
    for request in &script.requests {
        let text = String::from_utf8_lossy(request).to_ascii_lowercase();
        assert!(!text.contains("cookie") && !text.contains("evil"), "{text}");
    }
    // Control: a jar that stores what it is handed does send it back.
    let jar: Vec<&str> = planted
        .lines()
        .filter_map(|line| line.strip_prefix("Set-Cookie: "))
        .collect();
    assert!(format!("Cookie: {}\r\n", jar.join("; ")).contains("sid=evil"));
}

// ── CWE-1389 ─────────────────────────────────────────────────────────────────

/// The client's own numbers are decimal only: a leading zero is not octal and
/// `0x` is refused. A host written in another radix is not reinterpreted: the
/// connector gets exactly the text that goes into `Host`, so the two cannot
/// name different machines.
#[test]
fn cwe_1389_no_number_is_read_in_another_radix() {
    let ten = response("Content-Length: 010\r\n", b"0123456789ab");
    let got = Fake::serving(&[&ten]).get(&client()).unwrap();
    assert_eq!(got.body, b"0123456789");
    let hex = response("Content-Length: 0x2\r\n", b"ok");
    assert!(matches!(
        fails_with(&hex, &client()),
        HttpClientError::Http(http1::Http1ParseError::InvalidContentLength(_))
    ));

    let fake = Fake::serving(&[OK]);
    client()
        .get_with(&fake, &fake, "http://example.test:010/")
        .unwrap();
    assert_eq!(fake.0.borrow().hosts[0].1, 10);
    let fake = Fake::serving(&[OK]);
    let got = client().get_with(&fake, &fake, "http://example.test:0x50/");
    assert!(
        matches!(got, Err(HttpClientError::InvalidHeaderValue { name: "Host" })),
        "{got:?}"
    );
    assert_eq!(fake.ops(), []);

    for host in ["0177.0.0.1", "0x7f.1", "2130706433", "127.1"] {
        let fake = Fake::serving(&[OK]);
        client()
            .get_with(&fake, &fake, &format!("http://{host}/"))
            .unwrap();
        let script = fake.0.borrow();
        assert_eq!(script.hosts, [(host.to_string(), 80)]);
        let line = format!("\r\nHost: {host}\r\n");
        assert!(String::from_utf8_lossy(&script.requests[0]).contains(&line));
        // Control: a filter that compares text lets each of these loopback
        // spellings through, so the check belongs on the resolved address.
        assert_ne!(host, "127.0.0.1");
    }
    // Control: reading a leading zero as octal gives another length.
    assert_eq!(u32::from_str_radix("010", 8), Ok(8));
}
