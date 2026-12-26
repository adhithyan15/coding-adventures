//! Exploit tests, one class each (BR10 §2). The classes this crate declares
//! are in `code/specs/http1-client.hardening.json`. Everything runs against the
//! fake transport in `support`, except where a real listener is the point.

// Test code may panic; the library may not (BR10 §3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::panic_in_result_fn,
    clippy::let_underscore_must_use,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division_remainder_used
)]

mod support;

use http1_client::*;
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener};
use std::time::Duration;
use support::*;
use tcp_client::{ConnectOptions, TcpError};

/// #23101 (in this client), CWE-444.
#[test]
fn cwe_444_conflicting_framing_is_refused() {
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
    // Two framings at once, and a coding this client cannot undo.
    use HttpClientError as E;
    for (headers, expected) in [
        ("Content-Length: 2\r\nTransfer-Encoding: chunked\r\n", "length"),
        ("Transfer-Encoding: gzip\r\nContent-Length: 2\r\n", "length"),
        ("Content-Length: 2\nTransfer-Encoding : chunked\n", "length"),
        ("Transfer-Encoding: gzip\r\n", "coding"),
        ("Transfer-Encoding : gzip\r\n", "coding"),
        ("Transfer-Encoding:\r\n gzip\r\n", "coding"),
        ("Transfer-Encoding: \"chunked\"\r\n", "coding"),
        ("Content-Length: 2\rContent-Length: 5\r\n", "length"),
        ("Content-Length: 0x2\r\n", "length"),
        ("Content-Length: 2,2\r\n", "length"),
        ("Content-Length: 2\r\n 5\r\n", "length"),
        ("Content-Length: 2\r\nContent-Length : 3\r\n", "length"),
    ] {
        let got = fails_with(&response(headers, b"ok"), &client());
        let kind = match got {
            E::InvalidContentLength | E::Http(http1::Http1ParseError::InvalidContentLength(_)) => {
                "length"
            }
            E::UnsupportedTransferCoding => "coding",
            other => panic!("{headers:?}: {other}"),
        };
        assert_eq!(kind, expected, "{headers:?}");
    }
    // Control: the same header written properly is accepted.
    let good = response("X: a\r\nContent-Length: 2\r\n", b"ok");
    assert_eq!(Fake::serving(&[&good]).get(&client()).unwrap().body, b"ok");
}
/// CWE-789: a declared length is never asked of the transport in one piece;
/// reads stay 8 KiB. (That it allocates nothing is measured in `cwe_heap.rs`.)
#[test]
fn cwe_789_declared_length_is_not_asked_for_at_once() {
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
/// One byte every 29 s stays inside a 30 s read timeout; the overall deadline
/// still ends the call, in the head and in either kind of body.
#[test]
fn cwe_400_a_trickling_server_meets_the_deadline() {
    // Over 300 s at 29 s a byte, and under the hour the limit can be raised to.
    let long = "x".repeat(60);
    for response in [
        format!("HTTP/1.0 200 OK\r\nX-Slow: {long}\r\n\r\n"),
        format!("HTTP/1.0 200 OK\r\nContent-Length: 60\r\n\r\n{long}"),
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

        // Control: the same input succeeds once the limit is raised, so it was
        // the limit that refused it, and it does outlast the default.
        let roomy = HttpClient {
            total_timeout: MAX_TIMEOUT,
            ..client()
        };
        let fake = Fake::serving(&[response.as_bytes()]);
        fake.0.borrow_mut().segment = 1;
        fake.0.borrow_mut().tick = Duration::from_secs(29);
        assert_eq!(fake.get(&roomy).unwrap().head.status, 200);
        assert!(fake.0.borrow().now > DEFAULT_TOTAL_TIMEOUT);
    }
}
#[test]
fn cwe_834_interim_floods_are_bounded() {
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
/// Each public field at its bounds. A refused configuration does not connect.
#[test]
fn cwe_1284_limits_and_timeouts_are_validated() {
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
fn cwe_770_head_limit_is_exact_however_the_head_arrives() {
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
fn cwe_770_declared_length_limit_is_exact() {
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
#[test]
fn cwe_129_a_transport_that_returns_too_much_is_refused() {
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
#[test]
fn cwe_400_url_length_limit_is_exact_for_callers_and_redirects() {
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
    let to = |location: &str| format!("HTTP/1.0 302 Found\r\nLocation: {location}\r\n\r\n");
    // A redirect is held to it twice. The `Location` as sent is checked before
    // it is resolved, even one that would resolve to something short...
    let dots = format!("/{}b", "x/../".repeat(MAX_URL_BYTES / 5 + 1));
    // ...and so is what it resolves to: a short relative reference against a
    // base already at the limit.
    let base = format!("{prefix}{}/", "a".repeat(MAX_URL_BYTES - prefix.len() - 1));
    for (url, location) in [(URL, dots.as_str()), (base.as_str(), "b")] {
        let fake = Fake::serving(&[to(location).as_bytes(), OK]);
        let got = roomy.get_with(&fake, &fake, url);
        assert!(matches!(got, Err(HttpClientError::UrlTooLong { .. })), "{got:?}");
        assert_eq!(fake.0.borrow().requests.len(), 1);
    }
}
/// Seeded fuzz of the caller's inputs and the redirect target: URL,
/// `Location`, user agent and body. CWE-20, CWE-93, CWE-113.
#[test]
fn cwe_113_urls_locations_and_agents_never_inject() {
    // Control: the client's request head, assembled from the same parts with
    // no check on any of them, takes a line from each.
    let unguarded = |target: &str, host: &str, agent: &str| {
        format!(
            "GET {target} HTTP/1.0\r\nHost: {host}\r\nUser-Agent: {agent}\r\n\
             Accept: */*\r\nConnection: close\r\n\r\n"
        )
    };
    let evil = "a\r\nEvil: 1";
    for request in [
        unguarded(evil, "h", "ok"),
        unguarded("/", evil, "ok"),
        unguarded("/", "h", evil),
    ] {
        assert!(request.contains("\r\nEvil: 1"), "{request:?}");
    }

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
fn cwe_248_hostile_framing_never_exceeds_limits() {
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
/// Exhaustive check of the end-of-stream size bound over a small domain: the
/// body is accepted whole exactly when it fits, whatever the segmentation.
#[test]
fn cwe_770_eof_body_limit_is_exact() {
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

                match client.get_with(&fake, &fake, URL) {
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
/// Hostile responses. Each is refused with the variant for its own reason.
#[test]
fn cwe_248_refuses_the_hostile_corpus() {
    use http1::Http1ParseError as P;
    use HttpClientError as E;
    let long_line = [b"HTTP/1.0 200 ".as_slice(), &[b'a'; 70_000]].concat();
    let many_lines = [
        b"HTTP/1.0 200 OK\r\n".as_slice(),
        &b"X-Filler: 0123456789\r\n".repeat(4_000),
    ]
    .concat();
    type Expected = fn(&E) -> bool;
    let bad_length: Expected = |e| matches!(e, E::Http(P::InvalidContentLength(_)));
    let bad_status: Expected = |e| matches!(e, E::Http(P::InvalidStatus(_)));
    let too_large_head: Expected = |e| {
        matches!(
            e,
            E::ResponseHeadTooLarge {
                limit: DEFAULT_MAX_HEAD_BYTES
            }
        )
    };
    let corpus: &[(&str, &[u8], Expected)] = &[
        ("CWE-20 empty stream", b"", |e| {
            matches!(e, E::IncompleteResponseHead)
        }),
        ("CWE-20 only blank lines", b"\r\n\r\n", |e| {
            matches!(e, E::IncompleteResponseHead)
        }),
        ("CWE-20 too many blank lines", b"\r\n\r\n\r\n", |e| {
            matches!(e, E::InvalidStatusLine)
        }),
        ("CWE-20 garbage status line", b"garbage\r\n\r\n", |e| {
            matches!(e, E::Http(P::InvalidStartLine(_)))
        }),
        ("CWE-20 non-numeric status", b"HTTP/1.0 abc OK\r\n\r\n", bad_status),
        ("CWE-20 non-ASCII status", b"HTTP/1.0 \xff00 OK\r\n\r\n", bad_status),
        ("CWE-20 status below 100", b"HTTP/1.0 099 OK\r\n\r\n", |e| {
            matches!(e, E::InvalidStatusLine)
        }),
        ("CWE-20 status above 599", b"HTTP/1.0 600 OK\r\n\r\n", |e| {
            matches!(e, E::InvalidStatusLine)
        }),
        ("CWE-20 four-digit status", b"HTTP/1.0 0200 OK\r\n\r\n", |e| {
            matches!(e, E::InvalidStatusLine)
        }),
        (
            "CWE-20 non-numeric length",
            b"HTTP/1.0 200 OK\r\nContent-Length: x\r\n\r\n",
            bad_length,
        ),
        (
            "CWE-20 negative length",
            b"HTTP/1.0 200 OK\r\nContent-Length: -1\r\n\r\n",
            bad_length,
        ),
        (
            "CWE-190 length overflows usize",
            b"HTTP/1.0 200 OK\r\nContent-Length: 99999999999999999999999999\r\n\r\n",
            bad_length,
        ),
        (
            "CWE-789 enormous declared length",
            b"HTTP/1.0 200 OK\r\nContent-Length: 4294967295\r\n\r\n",
            |e| {
                matches!(
                    e,
                    E::ResponseBodyTooLarge {
                        limit: DEFAULT_MAX_BODY_BYTES
                    }
                )
            },
        ),
        (
            "CWE-130 body shorter than declared",
            b"HTTP/1.0 200 OK\r\nContent-Length: 9\r\n\r\nabc",
            |e| {
                matches!(
                    e,
                    E::Tcp(TcpError::UnexpectedEof {
                        expected: 9,
                        received: 3
                    })
                )
            },
        ),
        ("CWE-400 unterminated long line", &long_line, too_large_head),
        ("CWE-400 unterminated header block", &many_lines, too_large_head),
    ];

    for (label, bytes, expected) in corpus {
        let error = fails_with(bytes, &client());
        assert!(expected(&error), "{label}: {error:?}");
    }
}
/// Seeded fuzzing of the response bytes: whatever arrives, the client returns
/// (no panic) and never hands back more than the configured body bound.
#[test]
fn cwe_248_mutated_responses_return() {
    let seeds = [
        response("Content-Length: 4\r\n", b"body"),
        response("Content-Type: text/html\r\n", b"body"),
        b"HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\n\r\n".to_vec(),
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n".to_vec(),
        // Already at the body limit below, so one more byte is over it.
        response("", b"bodybody"),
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

        if let Ok(result) = client.get_with(&fake, &fake, URL) {
            assert!(result.body.len() <= 8, "case {case}");
        }
    }
}

// ── CWE-444: what is tolerated, and reads one way only ───────────────────────

/// The headers and body of an accepted response.
fn accepted(bytes: &[u8]) -> (Vec<(String, String)>, Vec<u8>) {
    let got = Fake::serving(&[bytes]).get(&client()).unwrap();
    let headers = got.head.headers.into_iter();
    (headers.map(|h| (h.name, h.value)).collect(), got.body)
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|&(name, value)| (name.into(), value.into()))
        .collect()
}

/// LF with or without CR, mixed in one head: every byte split agrees on where
/// the head ends, so body bytes never become headers or the reverse.
#[test]
fn cwe_444_bare_line_feeds_are_read_one_way() {
    for end_of_head in ["\n\n", "\r\n\n", "\n\r\n", "\r\n\r\n"] {
        let bytes =
            format!("HTTP/1.0 200 OK\nX: a\r\nContent-Length: 6{end_of_head}\nY: b\n");
        for segment in 0..bytes.len() {
            let fake = Fake::serving(&[bytes.as_bytes()]);
            fake.0.borrow_mut().segment = segment;
            let got = fake.get(&client()).unwrap();
            assert_eq!(got.body, b"\nY: b\n", "{end_of_head:?} {segment}");
            assert_eq!(got.head.headers.len(), 2);
        }
    }
}

/// A folded line used to be read as a header of its own.
#[test]
fn cwe_444_a_folded_line_never_becomes_a_header() {
    for (headers, expected) in [
        ("X: a\r\n Content-Length: 1\r\n", &[("X", "a Content-Length: 1")][..]),
        ("X: a\n\tTransfer-Encoding: gzip\n", &[("X", "a Transfer-Encoding: gzip")]),
        ("X:\r\n \t a\r\n  b\r\n", &[("X", "a b")]),
        // Nothing above to continue: the line is dropped.
        (" Content-Length: 1\r\nX: a\r\n", &[("X", "a")]),
    ] {
        let (got, body) = accepted(&response(headers, b"ok"));
        assert_eq!(got, pairs(expected), "{headers:?}");
        assert_eq!(body, b"ok", "{headers:?}");
    }
    // A fold inside Content-Length continues its value, visibly.
    let (got, body) = accepted(&response("Content-Length:\r\n 1\r\n", b"ok"));
    assert_eq!((got, body), (pairs(&[("Content-Length", "1")]), b"o".to_vec()));
    // Control: unfolded, the same text does set the length.
    assert_eq!(accepted(&response("Content-Length: 1\r\n", b"ok")).1, b"o");
}

/// Chromium trims SP and HTAB before the colon, and drops a name that is not
/// a token. Framing and the caller see the same list.
#[test]
fn cwe_444_a_space_before_the_colon_names_the_same_header() {
    for spaced in ["Content-Length ", "Content-Length\t", "content-length \t "] {
        let (got, body) = accepted(&response(&format!("{spaced}: 1\r\n"), b"ok"));
        assert_eq!(got, pairs(&[(spaced.trim_end(), "1")]), "{spaced:?}");
        assert_eq!(body, b"o", "{spaced:?}");
    }
    // Looser trimming would make each of these a Content-Length.
    for odd in [
        "Content-Length\u{b}",
        "Content-Length\u{a0}",
        "Content-Length\u{c}",
        "Content Length",
    ] {
        let headers = format!("{odd}: 1\r\n folded\r\nX: a\r\n");
        let (got, body) = accepted(&response(&headers, b"ok"));
        assert_eq!(got, pairs(&[("X", "a")]), "{odd:?}");
        assert_eq!(body, b"ok", "{odd:?}");
    }
}

/// A bare CR ends a header line, as in Chromium's `AssembleRawHeaders`, and
/// does not end the head, as in its `LocateEndOfHeaders`.
#[test]
fn cwe_444_a_bare_cr_ends_a_line_and_not_the_head() {
    for (headers, expected, body) in [
        (
            "X: a\rContent-Length: 1\r\n",
            &[("X", "a"), ("Content-Length", "1")][..],
            "o",
        ),
        (
            "X: a\r\rContent-Length: 1\n",
            &[("X", "a"), ("Content-Length", "1")],
            "o",
        ),
        (
            "X: a\r\n\rContent-Length: 1\r\n",
            &[("X", "a"), ("Content-Length", "1")],
            "o",
        ),
        // A fold after a CR; an empty piece does not close the header above.
        ("X: a\r b\r\n", &[("X", "a b")], "ok"),
        ("X: a\r\r b\r\n", &[("X", "a b")], "ok"),
        ("X: a\r\n\r\r\nY: b\r\n", &[("X", "a"), ("Y", "b")], "ok"),
        ("Content\rLength: 1\r\n", &[("Length", "1")], "ok"),
        ("Content-Length\r: 1\r\n", &[], "ok"),
    ] {
        let bytes = response(headers, b"ok");
        for segment in 0..bytes.len() {
            let fake = Fake::serving(&[&bytes]);
            fake.0.borrow_mut().segment = segment;
            let got = fake.get(&client()).unwrap();
            let names = got.head.headers.iter();
            let got_pairs: Vec<_> = names.map(|h| (h.name.clone(), h.value.clone())).collect();
            assert_eq!(got_pairs, pairs(expected), "{headers:?} {segment}");
            assert_eq!(got.body, body.as_bytes(), "{headers:?} {segment}");
        }
    }
    // It ends the status line too.
    let (got, body) = accepted(b"HTTP/1.0 200 OK\rContent-Length: 1\r\n\r\nok");
    assert_eq!((got, body), (pairs(&[("Content-Length", "1")]), b"o".to_vec()));
    // CR CR is not the empty line that ends a head.
    assert!(matches!(
        fails_with(b"HTTP/1.0 200 OK\r\rContent-Length: 1\r\ro", &client()),
        HttpClientError::IncompleteResponseHead
    ));
    // What it splits off is framing like any other line.
    assert!(matches!(
        fails_with(&response("X: a\rTransfer-Encoding: gzip\r\n", b"ok"), &client()),
        HttpClientError::UnsupportedTransferCoding
    ));
    // Control: read as a space, the CR would leave the body two bytes long.
    let unguarded = "X: a\rContent-Length: 1".replace('\r', " ");
    let line = format!("{unguarded}\r\n");
    assert_eq!(accepted(&response(&line, b"ok")).1, b"ok");
}

/// Property: however the lines of a head are broken, CR, LF or both, it reads
/// as it does with CR LF.
#[test]
fn cwe_444_every_line_break_reads_like_crlf() {
    const LINES: [&str; 8] = [
        "X: a",
        " folded",
        "Content-Length: 2",
        "Content-Length : 2",
        "junk",
        "Bad Name: 1",
        "\tmore",
        "Set-Cookie: k=v",
    ];
    const BREAKS: [&str; 4] = ["\r\n", "\n", "\r", "\r\r"];
    let mut rng = Rng(0x1234_5678_9abc_def1);
    for case in 0..3_000 {
        let lines: Vec<&str> = (0..rng.below(8))
            .map(|_| LINES[rng.below(LINES.len())])
            .collect();
        let head = |mut next: Box<dyn FnMut() -> &'static str + '_>| {
            let mut text = String::from("HTTP/1.0 200 OK");
            for line in &lines {
                text.push_str(next());
                text.push_str(line);
            }
            text + "\r\n\r\nok"
        };
        let plain = head(Box::new(|| "\r\n"));
        let mixed = head(Box::new(|| BREAKS[rng.below(BREAKS.len())]));
        // Refusals included: a fold onto a length is one.
        let read = |text: &str| {
            let got = Fake::serving(&[text.as_bytes()]).get(&client());
            format!("{:?}", got.map(|r| (r.head.headers, r.body)))
        };
        assert_eq!(read(&mixed), read(&plain), "case {case}: {mixed:?}");
    }
}

/// Differing `Location` headers are refused on any response, as Chromium's
/// `ERR_RESPONSE_HEADERS_MULTIPLE_LOCATION`.
#[test]
fn cwe_444_differing_locations_are_refused() {
    for head in [
        "302 Found\r\nLocation: /a\r\nLocation: /b\r\n",
        "302 Found\r\nLocation: /a\rlocation: /b\r\n",
        "302 Found\r\nLocation:\r\nLocation: /b\r\n",
        "200 OK\r\nLocation: /a\r\nLocation: /A\r\n",
        "103 Early Hints\r\nLocation: /a\r\nLocation: /b\r\n",
    ] {
        let bytes = format!("HTTP/1.0 {head}\r\n");
        let fake = Fake::serving(&[bytes.as_bytes(), OK]);
        let got = fake.get(&client());
        assert!(
            matches!(got, Err(HttpClientError::MultipleLocation)),
            "{head:?}: {got:?}"
        );
        assert_eq!(fake.0.borrow().requests.len(), 1, "{head:?}");
    }
    // Control: the same one twice is followed.
    let same = b"HTTP/1.0 302 Found\r\nLocation: /a\r\nLocation: /a\r\n\r\n";
    let fake = Fake::serving(&[same, OK]);
    assert!(fake.get(&client()).unwrap().final_url.ends_with("/a"));
}

/// Up to four bytes of CR and LF before a status line are skipped, as in
/// Chromium's `LocateStartOfStatusLine`; every split agrees.
#[test]
fn cwe_444_blank_lines_before_the_status_line_are_skipped() {
    for prefix in [
        "",
        "\n",
        "\r\n",
        "\r",
        "\r\r",
        "\r\r\n",
        "\r\r\n\n",
        "\n\n\n\n",
        "\r\n\r\n",
    ] {
        let bytes = [
            prefix.as_bytes(),
            INTERIM,
            prefix.as_bytes(),
            OK,
        ]
        .concat();
        for segment in 0..bytes.len() {
            let fake = Fake::serving(&[&bytes]);
            fake.0.borrow_mut().segment = segment;
            let got = fake.get(&client()).unwrap();
            assert_eq!(got.body, b"ok", "{prefix:?} {segment}");
        }
        // They count against the head limit.
        let one = [prefix.as_bytes(), OK].concat();
        let head = one.len() - 2;
        for (limit, fits) in [(head - 1, false), (head, true)] {
            let client = HttpClient {
                max_head_bytes: limit,
                ..client()
            };
            assert_eq!(Fake::serving(&[&one]).get(&client).is_ok(), fits, "{prefix:?}");
        }
    }
    // Five bytes, or anything else, is not a status line.
    for prefix in ["\n\n\n\n\n", "\r\n\r\n\r\n", " ", "x", "x\n\r\n"] {
        let bytes = [prefix.as_bytes(), OK].concat();
        let got = fails_with(&bytes, &client());
        assert!(
            matches!(
                got,
                HttpClientError::InvalidStatusLine | HttpClientError::Http(_)
            ),
            "{prefix:?}: {got:?}"
        );
    }
}

/// Header bytes are ISO-8859-1: each is the `char` of the same code point, so
/// none is refused and none is replaced.
#[test]
fn cwe_20_every_high_byte_keeps_its_code_point() {
    let value: Vec<u8> = (0x80..=0xff).collect();
    let bytes = [
        b"HTTP/1.0 200 caf\xe9\r\nX: ".as_slice(),
        &value,
        b"\r\n\r\nok",
    ]
    .concat();
    let got = Fake::serving(&[&bytes]).get(&client()).unwrap();
    let back: Vec<u32> = got.head.headers[0].value.chars().map(u32::from).collect();
    assert_eq!(back, value.iter().map(|&b| u32::from(b)).collect::<Vec<_>>());
    assert_eq!(got.head.reason, "caf\u{e9}");

    // A high byte in a Location is percent-encoded byte for byte, as
    // Chromium's `EscapeNonASCII` does.
    for (location, target) in [
        (&b"/caf\xe9"[..], "/caf%E9"),
        (b"/caf\xc3\xa9?q=\xff", "/caf%C3%A9?q=%FF"),
    ] {
        let redirect = [b"HTTP/1.0 302 Found\r\nLocation: ".as_slice(), location, b"\r\n\r\n"];
        let fake = Fake::serving(&[&redirect.concat(), OK]);
        let got = fake.get(&client()).unwrap();
        assert_eq!(got.final_url, format!("http://example.test{target}"));
        let request = fake.0.borrow().requests[1].clone();
        assert!(request.starts_with(format!("GET {target} HTTP/1.0\r\n").as_bytes()));
    }
}

/// NUL anywhere in a head refuses the whole response, as in Chromium's
/// `HttpResponseHeaders::TryToCreate`.
#[test]
fn cwe_20_nul_in_a_response_head_is_refused() {
    for head in [
        "HTTP/1.0\x00200 OK\r\n\r\n",
        "HTTP/1.0 200 O\0K\r\n\r\n",
        "\0HTTP/1.0 200 OK\r\n\r\n",
        "HTTP/1.0 200 OK\r\nA: x\0y\r\n\r\n",
        "HTTP/1.0 200 OK\r\nA: x\r\n y\0\r\n\r\n",
        "HTTP/1.0 200 OK\r\nContent-Length\0: 1\r\n\r\n",
        "HTTP/1.0 200 OK\r\njunk\0\r\n\r\n",
        "HTTP/1.1 103 Early Hints\r\nLink: \0\r\n\r\nHTTP/1.0 200 OK\r\n\r\n",
        "HTTP/1.0 302 Found\r\nLocation: http://a.test\0/x\r\n\r\n",
    ] {
        let fake = Fake::serving(&[head.as_bytes(), OK]);
        let got = fake.get(&client());
        assert!(
            matches!(got, Err(HttpClientError::NulInResponseHead)),
            "{head:?}: {got:?}"
        );
        assert_eq!(fake.0.borrow().requests.len(), 1, "{head:?}");
    }
    // Control: a body may hold NUL.
    let (_, body) = accepted(&response("", b"a\0b"));
    assert_eq!(body, b"a\0b");
}

/// Other control bytes are kept, as Chromium keeps them; none can reach a
/// request.
#[test]
fn cwe_20_other_controls_are_kept() {
    let (got, _) = accepted(&response("C: a\u{1}b\u{b}c\u{7f}d\te\r\n", b"ok"));
    assert_eq!(got, pairs(&[("C", "a\u{1}b\u{b}c\u{7f}d\te")]));

    // One in a name is not a space: the name is no token.
    let (got, body) = accepted(&response("Content-Length\u{1}: 1\r\n", b"ok"));
    assert_eq!((got, body), (Vec::new(), b"ok".to_vec()));
    // Nor is one stripped from a length.
    assert!(matches!(
        fails_with(&response("Content-Length: \u{b}1\r\n", b"ok"), &client()),
        HttpClientError::Http(http1::Http1ParseError::InvalidContentLength(_))
    ));
}

/// Lines with no colon or no name are skipped, folds included.
#[test]
fn cwe_444_a_skipped_line_names_no_header() {
    for line in [
        "Content-Length 1",
        "Content-Length",
        ": 1",
        ":Content-Length: 1",
        "Transfer-Encoding gzip",
        "Location /elsewhere",
        "Content-Length 1\r\n : 1",
        "junk\r\n Content-Length: 1",
    ] {
        let headers = format!("X: a\r\n{line}\r\nY: b\r\n");
        let (got, body) = accepted(&response(&headers, b"ok"));
        assert_eq!(got, pairs(&[("X", "a"), ("Y", "b")]), "{line:?}");
        assert_eq!(body, b"ok", "{line:?}");
        // As a redirect with no usable Location, it is handed back.
        let redirect = format!("HTTP/1.0 302 Found\r\n{line}\r\n\r\n");
        let fake = Fake::serving(&[redirect.as_bytes(), OK]);
        assert_eq!(fake.get(&client()).unwrap().head.status, 302, "{line:?}");
        assert_eq!(fake.0.borrow().requests.len(), 1);
    }
}

// ── CWE-20, 918: the host allow-list ─────────────────────────────────────────

/// Hosts that are not names or addresses. The first two are `github.com` to
/// glibc, which reads DNS presentation escapes.
const ODD_HOSTS: [&str; 12] = [
    r"git\hub.com",
    r"git\104ub.com",
    r"local\host",
    "a<b>.test",
    "a\"b.test",
    "a{b}|c^d`.test",
    "a!$&'()*+,;=.test",
    "[]",
    "[evil.test]",
    "[::1",
    "a]b.test",
    "[fe80::1%25eth0]",
];

/// The check this one replaced: visible ASCII, no `%`, and a colon only in
/// brackets.
fn unguarded_host_check(host: &str) -> bool {
    let graphic = host.bytes().all(|b| b.is_ascii_graphic() && b != b'%');
    let colons = if host.starts_with('[') {
        host.ends_with(']')
    } else {
        !host.contains(':')
    };
    graphic && colons
}

#[test]
fn cwe_20_a_host_that_is_no_hostname_is_never_connected_to() {
    for host in ODD_HOSTS {
        let fake = Fake::serving(&[OK]);
        let got = client().get_with(&fake, &fake, &format!("http://{host}/"));
        assert!(
            matches!(got, Err(HttpClientError::InvalidHeaderValue { name: "Host" })),
            "{host}: {got:?}"
        );
        assert_eq!(fake.ops(), [], "{host}");
    }
    // Control: without the allow-list, the escapes go through.
    assert!(unguarded_host_check(r"git\hub.com"));
    assert!(unguarded_host_check(r"git\104ub.com"));
    // Real names and addresses are still taken, `_` included.
    for host in ["Example.TEST", "a-b.c_d.test.", "127.0.0.1", "[::1]", "[FE80::1]"] {
        let fake = Fake::serving(&[OK]);
        let got = client().get_with(&fake, &fake, &format!("http://{host}:81/"));
        assert!(got.is_ok(), "{host}: {got:?}");
        assert_eq!(fake.0.borrow().hosts, [(host.to_ascii_lowercase(), 81)]);
    }
}

/// A connector that refuses `localhost` by name, as a caller guarding against
/// requests to itself would.
struct NotLocalhost(Fake);

impl Connector for NotLocalhost {
    fn connect(
        &self,
        host: &str,
        port: u16,
        options: &ConnectOptions,
    ) -> Result<Box<dyn Connection>, TcpError> {
        if host == "localhost" {
            return Err(TcpError::ConnectionRefused { addr: host.into() });
        }
        self.0.connect(host, port, options)
    }
}

#[test]
fn cwe_918_a_redirect_cannot_respell_a_blocked_host() {
    let away = |host: &str| format!("HTTP/1.0 302 Found\r\nLocation: http://{host}/\r\n\r\n");
    for host in [r"local\host", r"l\111calhost", r"\localhost"] {
        let redirect = away(host);
        let guarded = NotLocalhost(Fake::serving(&[redirect.as_bytes(), OK]));
        let got = client().get_with(&guarded, &guarded.0, URL);
        assert!(
            matches!(got, Err(HttpClientError::InvalidHeaderValue { name: "Host" })),
            "{host}: {got:?}"
        );
        // Only the first hop was ever connected.
        assert_eq!(guarded.0 .0.borrow().hosts.len(), 1, "{host}");
        // Control: the old check passes it, and the blocklist does not know it.
        assert!(unguarded_host_check(host) && host != "localhost");
    }
    // The blocklist does work on the name itself.
    let redirect = away("localhost");
    let guarded = NotLocalhost(Fake::serving(&[redirect.as_bytes(), OK]));
    assert!(matches!(
        client().get_with(&guarded, &guarded.0, URL),
        Err(HttpClientError::Tcp(TcpError::ConnectionRefused { .. }))
    ));
}

// ── CWE-93, 20 ───────────────────────────────────────────────────────────────

/// Every control byte in every value a caller puts into the request head.
#[test]
fn cwe_93_caller_values_never_add_a_line() {
    for control in (0u8..0x20).chain([0x7f]).map(char::from) {
        let evil = format!("a{control}Evil: 1");
        for (agent, url) in [
            (evil.clone(), URL.to_string()),
            ("ok".into(), format!("http://example.test/{evil}")),
            ("ok".into(), format!("http://example.test/?q={evil}")),
            ("ok".into(), format!("http://h{evil}/")),
            // Never sent, but handed back in `final_url`.
            ("ok".into(), format!("http://example.test/#{evil}")),
        ] {
            let fake = Fake::serving(&[OK]);
            let client = HttpClient {
                user_agent: agent,
                ..HttpClient::new()
            };
            // Leading and trailing blanks of a whole URL are trimmed, so the
            // value is refused, or sent without the control byte.
            let got = client.get_with(&fake, &fake, &url);
            for request in &fake.0.borrow().requests {
                assert_clean_request(request, b"");
            }
            assert!(got.is_err(), "{control:?} {url:?}");
        }
    }
    // Control: the same text without the control byte is sent.
    let fake = Fake::serving(&[OK]);
    let client = HttpClient {
        user_agent: "aEvil: 1".into(),
        ..HttpClient::new()
    };
    assert!(client.get_with(&fake, &fake, URL).is_ok());
}

/// A folded, LF-only or CR-broken `Location` cannot put a line into the next
/// request.
#[test]
fn cwe_113_a_tolerated_location_cannot_inject() {
    // A fold leaves a space in the URL, which is refused; a bare CR ends the
    // line, so `Evil` is a response header of its own.
    for (head, followed) in [
        ("Location: /a\r\n Evil: 1\r\n", false),
        ("Location: /a\n\tEvil: 1\n", false),
        ("Location : /a\n", true),
        ("Location: /a\rEvil: 1\r\n", true),
    ] {
        let redirect = format!("HTTP/1.0 302 Found\r\n{head}\r\n");
        let fake = Fake::serving(&[redirect.as_bytes(), OK]);
        let got = fake.get(&client());
        for request in &fake.0.borrow().requests {
            assert_clean_request(request, b"");
            assert!(!request.windows(6).any(|w| w == b"\nEvil:"));
        }
        assert_eq!(got.is_ok(), followed, "{head:?}");
    }
}

/// White space, a control byte or `%` in a host is refused before connecting,
/// so it reaches neither the resolver nor the `Host` header.
#[test]
fn cwe_113_a_host_that_is_not_visible_ascii_is_never_connected_to() {
    for location in [
        &b"http://a.test /x"[..],
        b"http://a.test\t.evil/x",
        b"http://a.test\x0b/x",
        b"http://a.test\x01/x",
        b"http://a .test:81/x",
        b"http://a%20.test/x",
        b"http://\xe9.test/x",
    ] {
        let redirect = [b"HTTP/1.0 302 Found\r\nLocation: ".as_slice(), location, b"\r\n\r\n"];
        let fake = Fake::serving(&[&redirect.concat(), OK]);
        let got = fake.get(&client());
        assert!(
            matches!(
                got,
                Err(HttpClientError::InvalidHeaderValue { name: "Host" })
            ),
            "{location:?}: {got:?}"
        );
        assert_eq!(fake.0.borrow().hosts.len(), 1, "{location:?}");
    }
    for url in ["http://a.test /x", "http://a .test/", "http://a%00.test/"] {
        let fake = Fake::serving(&[OK]);
        let got = client().get_with(&fake, &fake, url);
        assert!(
            matches!(
                got,
                Err(HttpClientError::InvalidHeaderValue { name: "Host" })
            ),
            "{url:?}: {got:?}"
        );
        assert_eq!(fake.ops(), [], "{url:?}");
    }
    // The limit of the check: `url-parser` has already lowercased the host, and
    // the Kelvin sign lowercases to ASCII `k` (#21899).
    let fake = Fake::serving(&[OK]);
    client()
        .get_with(&fake, &fake, "http://\u{212a}.test/")
        .unwrap();
    assert_eq!(fake.0.borrow().hosts[0].0, "k.test");
    // A bare CR ends the Location, so the host is what stands before it.
    let redirect = b"HTTP/1.0 302 Found\r\nLocation: http://b.test\r/x\r\n\r\n";
    let fake = Fake::serving(&[redirect, OK]);
    assert!(fake.get(&client()).is_ok());
    assert_eq!(fake.0.borrow().hosts[1], ("b.test".to_string(), 80));
    assert!(fake.0.borrow().requests[1].starts_with(b"GET / HTTP/1.0\r\nHost: b.test\r\n"));
    // Control: the URL parser keeps the space in the host, so without the
    // check the connector would be handed it.
    let parsed = url_parser::Url::parse("http://a.test /x").unwrap();
    assert_eq!(parsed.host.as_deref(), Some("a.test "));
}

/// A colon outside an IPv6 literal would give the connector a host that holds
/// a port, or half a bracket. Given or redirected to, it is never connected to.
#[test]
fn cwe_20_a_host_holding_a_colon_is_never_connected_to() {
    for url in [
        "http://a.test:0x50/",
        "http://a.test:80x/",
        "http://a.test:/",
        "http://a.test:b.test/",
        "http://a:b:80/",
        "http://[::1/",
    ] {
        let fake = Fake::serving(&[OK]);
        let got = client().get_with(&fake, &fake, url);
        assert!(
            matches!(got, Err(HttpClientError::InvalidHeaderValue { name: "Host" })),
            "{url:?}: {got:?}"
        );
        assert_eq!(fake.ops(), [], "{url:?}");
        let fake = Fake::serving(&[&redirect_to(url), OK]);
        assert!(fake.get(&client()).is_err(), "{url:?}");
        assert_eq!(fake.0.borrow().hosts.len(), 1, "{url:?}");
    }
    // Control: brackets hold their colons, and a number is a port.
    for url in ["http://[::1]:8080/", "http://[2001:db8::1]/", "http://a.test:8080/"] {
        let fake = Fake::serving(&[OK]);
        assert!(client().get_with(&fake, &fake, url).is_ok(), "{url:?}");
    }
}

/// `205 Reset Content` has no body: what follows its head is not one.
#[test]
fn cwe_444_a_reset_content_response_has_no_body() {
    // A coding is ignored with the body it would frame, as on a 204.
    for headers in [
        "",
        "Content-Length: 2\r\n",
        "Transfer-Encoding: chunked\r\n",
        "Transfer-Encoding: gzip\r\n",
    ] {
        for status in ["204 No Content", "205 Reset Content"] {
            let bytes = format!("HTTP/1.1 {status}\r\n{headers}\r\nok");
            assert_eq!(accepted(bytes.as_bytes()).1, b"", "{status} {headers:?}");
        }
    }
    // Both framings at once are refused on either.
    for status in ["204 No Content", "205 Reset Content"] {
        let bytes = format!(
            "HTTP/1.1 {status}\r\nContent-Length: 2\r\nTransfer-Encoding: chunked\r\n\r\n"
        );
        assert!(matches!(
            fails_with(bytes.as_bytes(), &client()),
            HttpClientError::InvalidContentLength
        ));
    }
}

/// An empty `Location` is no redirect (Chromium's `IsRedirect`).
#[test]
fn cwe_835_an_empty_location_is_not_followed() {
    let bytes = b"HTTP/1.0 302 Found\r\nLocation:\r\n\r\n";
    let fake = Fake::serving(&[bytes, OK]);
    assert_eq!(fake.get(&client()).unwrap().head.status, 302);
    assert_eq!(fake.0.borrow().requests.len(), 1);
}

/// The arguments the types allow: empty, not a URL, no host, odd schemes and
/// ports. Each is a typed refusal and nothing is sent.
#[test]
fn cwe_20_unusable_urls_are_refused_before_connecting() {
    for url in [
        "", "not a url", "http://", "http:///path", "http:path", "1http://x/",
        "http://host:99999/", "ftp://host/", "http://u:p@host/",
    ] {
        let fake = Fake::serving(&[OK]);
        assert!(client().get_with(&fake, &fake, url).is_err(), "{url:?}");
        assert_eq!(fake.ops(), []);
    }
    assert!(Fake::serving(&[OK]).get(&client()).is_ok());
}

// ── CWE-190, 197, 1335, 369: numbers ─────────────────────────────────────────

/// Lengths at and past the top of the integer types.
#[test]
fn cwe_190_a_length_past_usize_is_refused() {
    for length in ["18446744073709551616", "99999999999999999999999999"] {
        let bytes = response(&format!("Content-Length: {length}\r\n"), b"x");
        let got = fails_with(&bytes, &client());
        assert!(matches!(got, HttpClientError::Http(_)), "{got:?}");
    }
    // The largest value that parses is over the limit, not wrapped.
    let bytes = response("Content-Length: 18446744073709551615\r\n", b"x");
    assert!(matches!(
        fails_with(&bytes, &client()),
        HttpClientError::ResponseBodyTooLarge { .. }
    ));
}

/// A value one type too wide must not be cut down to a legal one: 65736 would
/// wrap to status 200, 65616 to port 80 and 4294967298 to a length of 2.
#[test]
fn cwe_197_wide_numbers_are_not_truncated() {
    let status = b"HTTP/1.0 65736 OK\r\nContent-Length: 0\r\n\r\n";
    assert!(matches!(
        fails_with(status, &client()),
        HttpClientError::Http(_)
    ));
    let fake = Fake::serving(&[OK]);
    let got = client().get_with(&fake, &fake, "http://example.test:65616/");
    assert!(matches!(got, Err(HttpClientError::Url(_))), "{got:?}");
    let long = response("Content-Length: 4294967298\r\n", b"ok");
    assert!(matches!(
        fails_with(&long, &client()),
        HttpClientError::ResponseBodyTooLarge { .. }
    ));
    // Control: each with the number it would have become is accepted.
    let status = b"HTTP/1.0 200 OK\r\nContent-Length: 0\r\n\r\n";
    assert!(Fake::serving(&[status]).get(&client()).is_ok());
    let fake = Fake::serving(&[OK]);
    assert!(client()
        .get_with(&fake, &fake, "http://example.test:80/")
        .is_ok());
    let short = response("Content-Length: 2\r\n", b"ok");
    assert_eq!(Fake::serving(&[&short]).get(&client()).unwrap().body, b"ok");
}

/// No number from the network or the caller is used as a shift count.
///
/// There is no exploit to attempt and no control: the library has no shift, so
/// no input reaches one. What follows is only a source scan, a tripwire for a
/// shift being added. It runs nothing. It is not backed by a lint: the denied
/// `arithmetic_side_effects` does not reject `1u32 << n` (checked by adding
/// one and running clippy).
#[test]
fn cwe_1335_source_scan_finds_no_shift() {
    let shifts = include_str!("../src/lib.rs")
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .filter(|line| {
            [" << ", " >> ", "<<=", ">>=", "_shl", "_shr"]
                .iter()
                .any(|op| line.contains(op))
        })
        .count();
    assert_eq!(shifts, 0);
}

/// Zero in every setting that may be zero is obeyed, not divided by.
#[test]
fn cwe_369_zero_settings_are_obeyed() {
    let none = HttpClient {
        max_redirects: 0,
        max_body_bytes: 0,
        max_interim_responses: 0,
        user_agent: String::new(),
        ..HttpClient::new()
    };
    let empty = b"HTTP/1.0 200 OK\r\nContent-Length: 0\r\n\r\n";
    assert!(Fake::serving(&[empty]).get(&none).is_ok());
    assert!(matches!(
        fails_with(OK, &none),
        HttpClientError::ResponseBodyTooLarge { limit: 0 }
    ));
    let redirect = b"HTTP/1.0 302 Found\r\nLocation: /n\r\n\r\n";
    assert!(matches!(
        fails_with(redirect, &none),
        HttpClientError::TooManyRedirects { limit: 0 }
    ));
    assert!(matches!(
        fails_with(&[INTERIM, empty].concat(), &none),
        HttpClientError::TooManyInterimResponses { limit: 0 }
    ));
    let fake = Fake::serving(&[empty]);
    fake.get(&none).unwrap();
    let request = String::from_utf8_lossy(&fake.0.borrow().requests[0]).into_owned();
    assert!(request.contains("\r\nUser-Agent: \r\n"), "{request:?}");
}

// ── CWE-129, 130, 252: positions, lengths, truncation ────────────────────────

/// The head scanner keeps two positions into its buffer. Deliver the same
/// interim-plus-final response split at every size.
#[test]
fn cwe_129_a_head_split_anywhere_is_scanned_in_bounds() {
    let bytes = [INTERIM, OK].concat();
    for segment in 1..=bytes.len() {
        let fake = Fake::serving(&[&bytes]);
        fake.0.borrow_mut().segment = segment;
        assert_eq!(fake.get(&client()).unwrap().body, b"ok", "{segment}");
    }
}

/// A declared length that disagrees with what arrives.
#[test]
fn cwe_130_a_length_that_disagrees_with_the_body() {
    let short = response("Content-Length: 9\r\n", b"abc");
    assert!(matches!(
        fails_with(&short, &client()),
        HttpClientError::Tcp(TcpError::UnexpectedEof {
            expected: 9,
            received: 3
        })
    ));
    let long = response("Content-Length: 1\r\n", b"abc");
    assert_eq!(Fake::serving(&[&long]).get(&client()).unwrap().body, b"a");
}

/// Cut anywhere, a response with a declared length is an error. (Without one,
/// HTTP/1.0 cannot tell a cut body from a complete one; NET05 says so.)
#[test]
fn cwe_252_a_cut_response_is_never_a_clean_success() {
    for len in 0..OK.len() {
        assert!(Fake::serving(&[&OK[..len]]).get(&client()).is_err(), "{len}");
    }
    assert!(Fake::serving(&[OK]).get(&client()).is_ok());
}

// ── CWE-835, 674 ─────────────────────────────────────────────────────────────

#[test]
fn cwe_835_redirect_loops_are_bounded() {
    let again: &[u8] = b"HTTP/1.0 302 Found\r\nLocation: /page\r\n\r\n";
    for limit in [0, 1, DEFAULT_MAX_REDIRECTS, MAX_REDIRECT_LIMIT] {
        let fake = Fake::serving(&vec![again; limit + 5]);
        let client = HttpClient {
            max_redirects: limit,
            ..client()
        };
        assert!(matches!(
            fake.get(&client),
            Err(HttpClientError::TooManyRedirects { .. })
        ));
        assert_eq!(fake.0.borrow().requests.len(), limit + 1);
    }
}

/// The most hops and interim responses the settings allow, on a 64 KiB stack.
/// Both are loops: the reads that bring each interim head in are all made from
/// the same stack depth, however many came before.
#[test]
fn cwe_674_the_longest_chains_run_on_a_small_stack() {
    let run = || {
        let hop = [
            INTERIM.repeat(MAX_INTERIM_LIMIT).as_slice(),
            b"HTTP/1.0 302 Found\r\nLocation: /page\r\n\r\n",
        ]
        .concat();
        let mut responses = vec![&hop[..]; MAX_REDIRECT_LIMIT];
        responses.push(OK);
        let fake = Fake::serving(&responses);
        // One read, one interim head.
        fake.0.borrow_mut().segment = INTERIM.len();
        let depths = Depths::default();
        let client = HttpClient {
            max_redirects: MAX_REDIRECT_LIMIT,
            max_interim_responses: MAX_INTERIM_LIMIT,
            ..client()
        };
        let probed = Probed(fake, depths.clone());
        let got = client.get_with(&probed, &probed.0, URL);
        let depths = depths.borrow().clone();
        (got.map(|response| response.body), depths)
    };
    let thread = std::thread::Builder::new().stack_size(64 * 1024);
    let (body, depths) = thread.spawn(run).unwrap().join().unwrap();
    assert_eq!(body.unwrap(), b"ok");
    assert_eq!(depths.len(), MAX_REDIRECT_LIMIT * MAX_INTERIM_LIMIT);
    assert!(depths.windows(2).all(|pair| pair[0] == pair[1]), "{depths:?}");
}

/// Where on the stack each interim head was read from.
type Depths = std::rc::Rc<std::cell::RefCell<Vec<usize>>>;

struct Probed(Fake, Depths);

struct ProbedStream(Box<dyn Connection>, Depths);

impl Connector for Probed {
    fn connect(
        &self,
        host: &str,
        port: u16,
        options: &ConnectOptions,
    ) -> Result<Box<dyn Connection>, TcpError> {
        let inner = self.0.connect(host, port, options)?;
        Ok(Box::new(ProbedStream(inner, self.1.clone())))
    }
}

impl Connection for ProbedStream {
    fn write_all(&mut self, data: &[u8]) -> Result<(), TcpError> {
        self.0.write_all(data)
    }
    fn flush(&mut self) -> Result<(), TcpError> {
        self.0.flush()
    }
    fn read_chunk(&mut self, max_bytes: usize) -> Result<Vec<u8>, TcpError> {
        let here = 0u8;
        let depth = std::ptr::from_ref(std::hint::black_box(&here)) as usize;
        let chunk = self.0.read_chunk(max_bytes)?;
        if chunk == INTERIM {
            self.1.borrow_mut().push(depth);
        }
        Ok(chunk)
    }
}

// ── CWE-601, 918, 319, 212 ───────────────────────────────────────────────────

fn redirect_to(target: &str) -> Vec<u8> {
    format!("HTTP/1.0 302 Found\r\nLocation: {target}\r\n\r\n").into_bytes()
}

#[test]
fn cwe_601_redirects_to_other_schemes_are_refused() {
    for target in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "data:text/html,hi",
        "app:settings",
        "ftp://example.test/",
    ] {
        let fake = Fake::serving(&[&redirect_to(target), OK]);
        let got = fake.get(&client());
        assert!(
            matches!(got, Err(HttpClientError::UnsupportedScheme(_))),
            "{target}: {got:?}"
        );
        assert_eq!(fake.0.borrow().requests.len(), 1);
    }
    // Control: an http target is followed.
    let fake = Fake::serving(&[&redirect_to("http://other.test/"), OK]);
    assert!(fake.get(&client()).is_ok());
}

/// The client has no address policy of its own. What it guarantees is that the
/// connector is asked about **every hop** before anything is sent there, so a
/// connector that resolves and checks can refuse. This one does.
struct PublicOnly(Fake);

impl PublicOnly {
    fn resolve(host: &str) -> IpAddr {
        let literal = host.trim_start_matches('[').trim_end_matches(']');
        // Public-looking names that a hostile DNS points inward.
        let answer = match literal.strip_suffix(".rebind.test") {
            Some("loop") => "127.0.0.1",
            Some("loop6") => "::1",
            Some("meta") => "169.254.169.254",
            Some("ten") => "10.0.0.1",
            Some("lan") => "192.168.1.1",
            Some("ula") => "fc00::1",
            Some("zero") => "0.0.0.0",
            Some("mapped") => "::ffff:127.0.0.1",
            Some("cgnat") => "100.64.0.1",
            Some("local6") => "fe80::1",
            Some("nat64") => "64:ff9b::7f00:1",
            _ if literal == "example.test" => "93.184.216.34",
            _ => literal,
        };
        answer.parse().expect("a known name or a literal")
    }

    /// A test's policy, not a complete one.
    fn public(address: IpAddr) -> bool {
        match address {
            IpAddr::V4(v4) => {
                let [first, second, ..] = v4.octets();
                !(first == 0
                    || (first == 100 && (64..128).contains(&second))
                    || v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_multicast()
                    || v4.is_broadcast())
            }
            IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
                Some(v4) => Self::public(v4.into()),
                None => {
                    let segments = v6.segments();
                    !(v6.is_loopback()
                        || v6.is_unspecified()
                        || v6.is_multicast()
                        || segments[0] & 0xfe00 == 0xfc00
                        || segments[0] & 0xffc0 == 0xfe80
                        || segments[..6] == [0x64, 0xff9b, 0, 0, 0, 0])
                }
            },
        }
    }
}

impl Connector for PublicOnly {
    fn connect(
        &self,
        host: &str,
        port: u16,
        options: &ConnectOptions,
    ) -> Result<Box<dyn Connection>, TcpError> {
        if !Self::public(Self::resolve(host)) {
            return Err(TcpError::ConnectionRefused { addr: host.into() });
        }
        self.0.connect(host, port, options)
    }
}

#[test]
fn cwe_918_redirect_to_loopback_and_private_addresses_is_refusable() {
    let literals = [
        "127.0.0.1", "[::1]", "169.254.169.254", "10.0.0.1", "192.168.1.1", "[fc00::1]",
        "0.0.0.0", "[::ffff:127.0.0.1]", "0.1.2.3", "100.64.0.1", "100.127.255.255",
        "224.0.0.1", "239.255.255.250", "255.255.255.255", "[fe80::1]", "[febf::1]",
        "[ff02::1]", "[64:ff9b::7f00:1]", "[::ffff:10.0.0.1]", "[::ffff:192.168.0.1]",
        "[::ffff:172.16.0.1]", "[::ffff:169.254.169.254]", "[::ffff:100.64.0.1]",
    ];
    // Control: the policy lets through what is just outside its ranges.
    for host in ["1.0.0.1", "100.63.255.255", "100.128.0.1", "[64:ff9c::1]", "[2001:db8::1]"] {
        let fake = Fake::serving(&[&redirect_to(&format!("http://{host}/")), OK]);
        let got = client().get_with(&PublicOnly(fake.clone()), &fake, "http://example.test/");
        assert!(got.is_ok(), "{host}: {got:?}");
    }
    let names = [
        "loop", "loop6", "meta", "ten", "lan", "ula", "zero", "mapped", "cgnat", "local6", "nat64",
    ]
        .map(|name| format!("{name}.rebind.test"));
    for host in literals.iter().map(|h| h.to_string()).chain(names) {
        let redirect = redirect_to(&format!("http://{host}/admin"));
        // Control: without the policy the client does go there.
        let open = Fake::serving(&[&redirect, OK]);
        assert!(open.get(&client()).is_ok(), "{host}");
        assert_eq!(open.0.borrow().hosts.len(), 2);

        let fake = Fake::serving(&[&redirect, OK]);
        let got = client().get_with(&PublicOnly(fake.clone()), &fake, "http://example.test/");
        assert!(
            matches!(got, Err(HttpClientError::Tcp(TcpError::ConnectionRefused { .. }))),
            "{host}: {got:?}"
        );
        assert_eq!(fake.0.borrow().requests.len(), 1, "{host}");
    }
}

/// There is no TLS here, so an `https` URL must be refused, never fetched as
/// though it were `http`.
#[test]
fn cwe_319_https_is_never_fetched_in_clear() {
    for url in ["https://example.test/", "HTTPS://example.test:80/", "wss://example.test/"] {
        let fake = Fake::serving(&[OK]);
        let got = client().post_form_with(&fake, &fake, url, b"password=1");
        assert!(matches!(got, Err(HttpClientError::UnsupportedScheme(_))), "{url}");
        assert_eq!(fake.ops(), [], "nothing connected, nothing written");
    }
    // A redirect up to https stops after the one clear request.
    let fake = Fake::serving(&[&redirect_to("https://example.test/secure"), OK]);
    assert!(matches!(
        fake.get(&client()),
        Err(HttpClientError::UnsupportedScheme(_))
    ));
    assert_eq!(fake.0.borrow().requests.len(), 1);
}

/// A redirected POST becomes a GET: the body and its headers go to the first
/// URL only, whether the next one is the same origin, another, or back again.
#[test]
fn cwe_212_post_body_is_not_replayed_on_redirect() {
    let secret = b"password=SECRET";
    let holds = |request: &[u8]| {
        let text = String::from_utf8_lossy(request);
        text.contains("SECRET") || text.contains("Content-")
    };
    for status in [301, 302] {
        let hop = |to: &str| format!("HTTP/1.0 {status} X\r\nLocation: {to}\r\n\r\n").into_bytes();
        let fake = Fake::serving(&[
            &hop("/same"),
            &hop("http://other.test/cross"),
            &hop("http://example.test/back"),
            OK,
        ]);
        client().post_form_with(&fake, &fake, URL, secret).unwrap();
        let requests = fake.0.borrow().requests.clone();
        assert!(holds(&requests[0])); // control: it was sent once
        assert_eq!(requests.len(), 4);
        for later in &requests[1..] {
            assert!(later.starts_with(b"GET ") && !holds(later));
        }
    }
    // 307 and 308 would replay the body; they are handed back, not followed.
    for status in [303, 307, 308] {
        let bytes = format!("HTTP/1.0 {status} X\r\nLocation: http://other.test/\r\n\r\n");
        let fake = Fake::serving(&[bytes.as_bytes(), OK]);
        let got = client().post_form_with(&fake, &fake, URL, secret).unwrap();
        assert_eq!(got.head.status, status);
        assert_eq!(fake.0.borrow().requests.len(), 1);
    }
}

// ── CWE-209 ──────────────────────────────────────────────────────────────────

#[test]
fn cwe_209_errors_hold_no_userinfo_or_body_bytes() {
    let clean = |error: HttpClientError| {
        let source = std::error::Error::source(&error).map(ToString::to_string);
        let text = format!("{error} {error:?} {source:?}");
        assert!(!text.contains("SECRET"), "{text}");
    };
    for url in [
        "http://user:SECRET@example.test/",
        "http://user:SECRET@example.test:99999/",
        "https://SECRET@example.test/",
        "http://example.test/ ?token=SECRET",
    ] {
        let fake = Fake::serving(&[OK]);
        clean(client().post_form_with(&fake, &fake, url, b"SECRET").unwrap_err());
    }
    // Server bytes in every part of the head that can be refused.
    let attacks: [&[u8]; 7] = [
        b"SECRET\r\n\r\n",
        b"HTTP/1.0 SECRET OK\r\n\r\n",
        b"SECRET/1.0 200 OK\r\n\r\n",
        b"HTTP/1.0 200 OK\r\nContent-Length: SECRET\r\n\r\n",
        b"HTTP/1.0 200 OK\r\nX: SECRET\xff\r\nContent-Length: x\r\n\r\n",
        b"HTTP/1.0 302 F\r\nLocation: /SECRET\r\nLocation: /x\r\n\r\n",
        b"HTTP/1.0 200 OK\r\nContent-Length: 1\r\nContent-Length: SECRET\r\n\r\n",
    ];
    for bytes in attacks {
        clean(fails_with(bytes, &client()));
    }
    // Control: the shared parser does quote the line it refuses.
    let quoted = http1::parse_response_head(attacks[3]).unwrap_err();
    assert!(quoted.to_string().contains("SECRET"));
}

// ── CWE-250 ──────────────────────────────────────────────────────────────────

/// `get_with` touches only what it is handed: aimed at a real listener with a
/// fake connector, nothing arrives there.
#[test]
fn cwe_250_injected_entry_points_use_no_ambient_authority() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();

    let fake = Fake::serving(&[OK]);
    client().get_with(&fake, &fake, &url).unwrap();
    assert_eq!(fake.0.borrow().requests.len(), 1);
    let nobody = listener.accept().map(|_| ()).unwrap_err();
    assert_eq!(nobody.kind(), std::io::ErrorKind::WouldBlock);

    // Control: the native default, given the same URL, does arrive.
    listener.set_nonblocking(false).unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut byte = [0];
        while !request.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).unwrap();
            request.push(byte[0]);
        }
        stream.write_all(OK).unwrap();
    });
    assert_eq!(client().get(&url).unwrap().body, b"ok");
    server.join().unwrap();
}
