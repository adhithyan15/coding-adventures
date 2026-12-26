//! Interim responses, strict status lines, the deadline and properties, all
//! against the fake transport and clock in `support`. Exploit tests are in
//! `cwe_network.rs`, injected faults in `faults.rs`.

// Test code may panic; the library may not (BR10 §3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::panic_in_result_fn,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division_remainder_used
)]

use http1_client::*;
use std::time::Duration;

mod support;
use support::*;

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
        // CR and LF are the head's own line breaks, and NUL in a header value
        // is SP before the URL is read.
        if !matches!(control, '\r' | '\n' | '\0') {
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
    let redirect = b"HTTP/1.0 302 Found\r\nLocation: /next#a\0b\r\n\r\n";
    let fake = Fake::serving(&[redirect, OK]);
    let response = client().get_with(&fake, &fake, "http://example.test/");
    assert_eq!(response.unwrap().final_url, "http://example.test/next#a b");
    let fake = Fake::serving(&[OK]);
    let url = "http://example.test/#a b%00~\u{e9}";
    let response = client().get_with(&fake, &fake, url).unwrap();
    assert_eq!(response.final_url, url);
}

// ── Deadline (#23098) ────────────────────────────────────────────────────────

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
