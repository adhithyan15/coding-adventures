//! A differential oracle for response heads: what Chromium does with the same
//! bytes, written again here, against what this client does.
//!
//! The Chromium side follows the source at commit
//! `496fa8bdb2890e6b734d8099f98c323a3aa7ed16` of
//! <https://github.com/chromium/chromium>; each function cites its file under
//! `net/http/` and the function it restates. It is a second implementation on
//! purpose: it shares no code with the client, so a slip in one shows as a
//! divergence.
//!
//! A divergence is allowed only if it has a name in [`Stricter`], and each name
//! says where the difference is tracked. Anything else is a failure. In
//! particular the client may never accept what Chromium refuses.
//!
//! Not modelled: `Content-Disposition`, which the client does not check and
//! NET05 lists as more lenient; it is not generated.

// Test code may panic; the library may not (BR10 §3.9).
#![allow(
    dead_code,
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

use http1_client::*;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;
use tcp_client::{ConnectOptions, TcpError};

// ── Chromium ─────────────────────────────────────────────────────────────────

/// `http_util.cc`, `HttpUtil::LocateStartOfStatusLine`: "http", in any case,
/// at most 4 bytes in.
fn start_of_status_line(b: &[u8]) -> Option<usize> {
    let last = b.len().checked_sub(4)?.min(4);
    (0..=last).find(|&i| b[i..i + 4].eq_ignore_ascii_case(b"http"))
}

/// `http_util.cc`, `LocateEndOfHeadersHelper` (through
/// `HttpUtil::LocateEndOfHeaders`): LF, an optional CR, LF.
fn end_of_headers(b: &[u8], from: usize) -> Option<usize> {
    let (mut last, mut was_lf) = (0, false);
    for (i, &c) in b.iter().enumerate().skip(from) {
        if c == b'\n' {
            if was_lf {
                return Some(i + 1);
            }
            was_lf = true;
        } else if c != b'\r' || last != b'\n' {
            was_lf = false;
        }
        last = c;
    }
    None
}

fn lws(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

fn trim(mut s: &[u8]) -> &[u8] {
    while s.first().is_some_and(|&c| lws(c)) {
        s = &s[1..];
    }
    while s.last().is_some_and(|&c| lws(c)) {
        s = &s[..s.len() - 1];
    }
    s
}

/// `http_util.cc`, `IsLineSegmentContinuable`.
fn continuable(line: &[u8]) -> bool {
    matches!(line.iter().position(|&c| c == b':'), Some(1..)) && !lws(line[0])
}

/// `http_util.cc`, `HttpUtil::IsToken`.
fn token(name: &[u8]) -> bool {
    !name.is_empty()
        && name
            .iter()
            .all(|&c| c > 0x20 && c < 0x7f && !b"\"(),/:;<=>?@[\\]{}".contains(&c))
}

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&c| char::from(c)).collect()
}

/// One response head, as Chromium reads it.
struct Head {
    /// Where "http" was found, and where the head ends.
    start: usize,
    end: usize,
    status: Vec<u8>,
    headers: Vec<(String, String)>,
}

impl Head {
    /// `http_util.cc`, `HttpUtil::AssembleRawHeaders` (with
    /// `FindStatusLineEnd`) and then `HttpUtil::HeadersIterator::GetNext`.
    fn read(bytes: &[u8], start: usize, end: usize) -> Self {
        let newline = |c: &u8| matches!(c, b'\r' | b'\n');
        let input = &bytes[start..end];
        let status_end = input.iter().position(newline).unwrap_or(input.len());
        let mut raw: Vec<Vec<u8>> = Vec::new();
        let mut open = false;
        for line in input[status_end..].split(newline).filter(|l| !l.is_empty()) {
            if open && lws(line[0]) {
                let skip = line.iter().position(|&c| !lws(c)).unwrap_or(line.len());
                let last = raw.last_mut().unwrap();
                last.push(b' ');
                last.extend_from_slice(&line[skip..]);
            } else {
                raw.push(line.to_vec());
                open = continuable(line);
            }
        }
        let headers = raw
            .iter()
            .filter_map(|line| {
                let colon = line.iter().position(|&c| c == b':')?;
                if colon == 0 || lws(line[0]) {
                    return None;
                }
                let name = trim(&line[..colon]);
                token(name).then(|| (latin1(name), latin1(trim(&line[colon + 1..]))))
            })
            .collect();
        Self {
            start,
            end,
            status: input[..status_end].to_vec(),
            headers,
        }
    }

    fn values<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.headers
            .iter()
            .filter(move |(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// `http_util.cc`, `HttpUtil::HeadersContainMultipleCopiesOfField`.
    fn differ(values: impl IntoIterator<Item = String>) -> bool {
        let mut values = values.into_iter();
        values
            .next()
            .is_some_and(|first| values.any(|other| other != first))
    }

    /// `http_response_headers.cc`, `HttpResponseHeaders::IsChunkEncoded`:
    /// HTTP/1.1 and a `chunked` among the codings. A chunked response is not
    /// held to one `Content-Length` (`ParseResponseHeaders`).
    fn chunked(&self) -> bool {
        self.status.starts_with(b"HTTP/1.")
            && self.status.get(7).is_some_and(|&minor| minor >= b'1')
            && self
                .values("Transfer-Encoding")
                .flat_map(|value| value.split(','))
                .any(|coding| coding.trim_matches([' ', '\t']).eq_ignore_ascii_case("chunked"))
    }

    /// `http_response_headers.cc`, `AddHeaderContainingCommas`: a
    /// `Content-Length` is one value per comma-separated piece.
    fn length_pieces(&self) -> Vec<String> {
        self.values("Content-Length")
            .flat_map(|value| {
                let mut quoted = false;
                value
                    .split(move |c| {
                        quoted ^= c == '"';
                        c == ',' && !quoted
                    })
                    .map(|piece| piece.trim_matches([' ', '\t']).to_string())
            })
            .collect()
    }
}

enum Chromium {
    /// No "http" in the first bytes: HTTP/0.9, or nothing at all.
    NoStatusLine,
    /// The head has no end: `DoReadHeadersComplete` takes what there is.
    CutOff,
    /// `http_response_headers.cc`, `HttpResponseHeaders::TryToCreate`.
    Nul(Head),
    /// `http_stream_parser.cc`, `ParseResponseHeaders`.
    MultipleContentLength(Head),
    MultipleLocation(Head),
    Head(Head),
}

fn chromium(bytes: &[u8]) -> Chromium {
    let Some(start) = start_of_status_line(bytes) else {
        return Chromium::NoStatusLine;
    };
    let Some(end) = end_of_headers(bytes, start) else {
        return Chromium::CutOff;
    };
    let head = Head::read(bytes, start, end);
    if bytes[..end].contains(&0) {
        Chromium::Nul(head)
    } else if !head.chunked() && Head::differ(head.length_pieces()) {
        Chromium::MultipleContentLength(head)
    } else if Head::differ(head.values("Location").map(str::to_string)) {
        Chromium::MultipleLocation(head)
    } else {
        Chromium::Head(head)
    }
}

// ── The differences that are allowed ─────────────────────────────────────────

/// Where the client refuses what Chromium takes. A new one needs a name here,
/// a place it is tracked and a row in NET05.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stricter {
    /// The status line must be exactly `HTTP/1.x 3DIGIT` (#23587).
    StatusLineSpelling,
    /// `Content-Length: 2,2` (#23587).
    CommaContentLength,
    /// A signed or unparseable length, which Chromium ignores (#23587).
    UnreadableContentLength,
    /// Bytes other than CR and LF before the status line (#23587).
    JunkBeforeStatusLine,
    /// No status line (#23587).
    Http09,
    /// A head cut off by close (#23587).
    CutOffHead,
    /// `Transfer-Encoding`: chunked is not decoded yet (#23198).
    TransferEncoding,
    /// A redirect's body is read before it is followed, so a short or
    /// over-long one is an error where Chromium redirects (#23587, comment).
    RedirectBodyRead,
    /// `101` without `Upgrade` having been sent (NET05, Response Rules).
    UnaskedProtocolSwitch,
    /// A configured limit: interim responses or body size (NET05, Limits).
    ClientLimit,
}

/// The client's status check, restated: the status, or `None` if the line is
/// not exactly formed.
fn exact_status(s: &[u8]) -> Option<u16> {
    let formed = s.len() >= 12
        && s.starts_with(b"HTTP/1.")
        && s[7].is_ascii_digit()
        && s[8] == b' '
        && s[9..12].iter().all(u8::is_ascii_digit)
        && s.get(12).is_none_or(|&c| c == b' ');
    let status = formed.then(|| latin1(&s[9..12]).parse::<u16>().unwrap())?;
    (100..=599).contains(&status).then_some(status)
}

fn bad_head(error: &HttpClientError) -> bool {
    use HttpClientError as E;
    matches!(
        error,
        E::InvalidStatusLine | E::Http(_) | E::IncompleteResponseHead
    )
}

fn bad_length(error: &HttpClientError) -> bool {
    matches!(
        error,
        HttpClientError::InvalidContentLength
            | HttpClientError::Http(http1::Http1ParseError::InvalidContentLength(_))
    )
}

/// Hold one outcome, of a client that follows no redirect, against Chromium's
/// reading of the same bytes. `Ok(None)` is agreement.
fn judge(
    input: &[u8],
    got: &Result<HttpResponse, HttpClientError>,
) -> Result<Option<Stricter>, String> {
    use HttpClientError as E;
    let error = got.as_ref().err();
    // The client refused, in a way `fits`, for the named reason.
    let refused = |fits: bool, why: Option<Stricter>| {
        if fits {
            Ok(why)
        } else {
            Err(format!("expected a refusal ({why:?}), got {got:?}"))
        }
    };
    let mut rest = input;
    let mut interim = 0;
    loop {
        let first = interim == 0;
        let reading = chromium(rest);
        let head = match &reading {
            Chromium::NoStatusLine => {
                // After an interim response Chromium refuses this too.
                let why = (first && !rest.is_empty()).then_some(Stricter::Http09);
                let nul = matches!(error, Some(E::NulInResponseHead));
                return refused(error.is_some_and(bad_head) || nul, why);
            }
            Chromium::CutOff => {
                let nul = matches!(error, Some(E::NulInResponseHead));
                return refused(
                    error.is_some_and(bad_head) || nul,
                    Some(Stricter::CutOffHead),
                );
            }
            Chromium::Nul(head)
            | Chromium::MultipleContentLength(head)
            | Chromium::MultipleLocation(head)
            | Chromium::Head(head) => head,
        };
        if rest[..head.start].iter().any(|&c| c != b'\r' && c != b'\n') {
            let nul = matches!(error, Some(E::NulInResponseHead));
            return refused(
                error.is_some_and(bad_head) || nul,
                Some(Stricter::JunkBeforeStatusLine),
            );
        }
        if matches!(reading, Chromium::Nul(_)) {
            return refused(matches!(error, Some(E::NulInResponseHead)), None);
        }
        let Some(status) = exact_status(&head.status) else {
            return refused(
                error.is_some_and(bad_head),
                Some(Stricter::StatusLineSpelling),
            );
        };
        if matches!(reading, Chromium::MultipleContentLength(_)) {
            return refused(error.is_some_and(bad_length), None);
        }

        // Framing the client refuses and Chromium does not.
        let lengths: Vec<&str> = head.values("Content-Length").collect();
        let digits = |v: &str| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit());
        // A length too large to hold is only read where it could frame a body.
        let coded = head.values("Transfer-Encoding").next().is_some();
        let unframed = coded || status < 200 || matches!(status, 204 | 304);
        let unreadable = |v: &&str| !digits(v) || (!unframed && v.parse::<usize>().is_err());
        if lengths.iter().any(unreadable) {
            let pieces = head.length_pieces();
            let why = if pieces.iter().all(|p| digits(p)) {
                Stricter::CommaContentLength
            } else {
                Stricter::UnreadableContentLength
            };
            return refused(error.is_some_and(bad_length), Some(why));
        }
        if matches!(reading, Chromium::MultipleLocation(_)) {
            // With a coding, a length the client cannot hold may stop it first.
            let first = coded && error.is_some_and(bad_length);
            let fits = first || matches!(error, Some(E::MultipleLocation));
            return refused(fits, None);
        }

        if coded && !lengths.is_empty() {
            return refused(
                error.is_some_and(bad_length),
                Some(Stricter::TransferEncoding),
            );
        }
        let bodyless = status < 200 || matches!(status, 204 | 205 | 304);
        if coded && !bodyless && matches!(error, Some(E::UnsupportedTransferCoding)) {
            return Ok(Some(Stricter::TransferEncoding));
        }

        if status == 101 {
            return refused(
                matches!(error, Some(E::UnsupportedProtocolSwitch)),
                Some(Stricter::UnaskedProtocolSwitch),
            );
        }
        if status < 200 {
            if interim == DEFAULT_MAX_INTERIM_RESPONSES {
                return refused(
                    matches!(error, Some(E::TooManyInterimResponses { .. })),
                    Some(Stricter::ClientLimit),
                );
            }
            interim += 1;
            rest = &rest[head.end..];
            continue;
        }

        // A final head. `http_response_headers.cc`, `IsRedirect`: 301 and 302
        // with a Location that is not empty (303, 307, 308 are #23096).
        let location = head.values("Location").find(|v| !v.is_empty());
        let redirect = matches!(status, 301 | 302) && location.is_some();
        if coded && !bodyless && matches!(error, Some(E::UnsupportedBodyFraming(_))) {
            return Ok(Some(Stricter::TransferEncoding));
        }
        // `http_stream_parser.cc`, `CalculateResponseBodySize`.
        let after = &rest[head.end..];
        let length = lengths.first().and_then(|v| v.parse::<usize>().ok());
        if redirect {
            let unread = length.is_some_and(|n| n > after.len() || n > DEFAULT_MAX_BODY_BYTES);
            let chunked = coded && matches!(error, Some(E::UnsupportedBodyFraming(_)));
            return match error {
                Some(E::TooManyRedirects { .. }) => Ok(None),
                _ if chunked => Ok(Some(Stricter::TransferEncoding)),
                Some(E::Tcp(TcpError::UnexpectedEof { .. }) | E::ResponseBodyTooLarge { .. })
                    if unread =>
                {
                    Ok(Some(Stricter::RedirectBodyRead))
                }
                _ => Err(format!("Chromium redirects, the client gave {got:?}")),
            };
        }
        let want = match length {
            _ if bodyless => &after[..0],
            Some(n) if n > DEFAULT_MAX_BODY_BYTES => {
                return refused(
                    matches!(error, Some(E::ResponseBodyTooLarge { .. })),
                    Some(Stricter::ClientLimit),
                );
            }
            // Chromium: `ERR_CONTENT_LENGTH_MISMATCH`.
            Some(n) if n > after.len() => {
                let short = matches!(error, Some(E::Tcp(TcpError::UnexpectedEof { .. })));
                return refused(short, None);
            }
            Some(n) => &after[..n],
            None => after,
        };
        let Ok(response) = got else {
            return Err(format!("Chromium takes it, the client gave {got:?}"));
        };
        let headers: Vec<(String, String)> = response
            .head
            .headers
            .iter()
            .map(|h| (h.name.clone(), h.value.clone()))
            .collect();
        return if (response.head.status, &headers, response.body.as_slice())
            == (status, &head.headers, want)
        {
            Ok(None)
        } else {
            Err(format!(
                "read differently: {response:?}, Chromium {status} {:?} {want:?}",
                head.headers
            ))
        };
    }
}

// ── Transport ────────────────────────────────────────────────────────────────

#[derive(Default)]
struct World {
    responses: Vec<Vec<u8>>,
    next: usize,
    requests: Vec<Vec<u8>>,
    hosts: Vec<String>,
    seed: u64,
}

#[derive(Clone)]
struct Net(Rc<RefCell<World>>);

impl Net {
    fn serving(responses: Vec<Vec<u8>>, seed: u64) -> Self {
        Self(Rc::new(RefCell::new(World {
            responses,
            seed,
            ..World::default()
        })))
    }
}

impl Connector for Net {
    fn connect(
        &self,
        host: &str,
        _: u16,
        _: &ConnectOptions,
    ) -> Result<Box<dyn Connection>, TcpError> {
        let mut world = self.0.borrow_mut();
        world.hosts.push(host.into());
        let data = world.responses.get(world.next).cloned().unwrap_or_default();
        world.next += 1;
        world.requests.push(Vec::new());
        Ok(Box::new(Stream {
            world: self.0.clone(),
            data,
            at: 0,
            request: world.requests.len() - 1,
            rng: Rng(world.seed | 1),
            style: world.seed % 4,
        }))
    }
}

/// Hands the response out whole, a byte at a time, or in random pieces.
struct Stream {
    world: Rc<RefCell<World>>,
    data: Vec<u8>,
    at: usize,
    request: usize,
    rng: Rng,
    style: u64,
}

impl Connection for Stream {
    fn write_all(&mut self, data: &[u8]) -> Result<(), TcpError> {
        self.world.borrow_mut().requests[self.request].extend_from_slice(data);
        Ok(())
    }
    fn flush(&mut self) -> Result<(), TcpError> {
        Ok(())
    }
    fn read_chunk(&mut self, max: usize) -> Result<Vec<u8>, TcpError> {
        let piece = match self.style {
            0 => max,
            1 => 1,
            2 => 1 + self.rng.below(4),
            _ => 1 + self.rng.below(40),
        };
        let end = (self.at + piece.min(max)).min(self.data.len());
        let out = self.data[self.at..end].to_vec();
        self.at = end;
        Ok(out)
    }
}

struct Still;

impl Clock for Still {
    fn now(&self) -> Duration {
        Duration::ZERO
    }
}

// ── Generator ────────────────────────────────────────────────────────────────

#[derive(Clone, Copy)]
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a>(&mut self, of: &[&'a [u8]]) -> &'a [u8] {
        of[self.below(of.len())]
    }
}

const BREAKS: &[&[u8]] = &[
    b"\r\n", b"\r\n", b"\r\n", b"\n", b"\n", b"\r", b"\r\r\n", b"\n\r", b"\r\r", b"\r\n\r",
    b"\r \n", b"\n\r\r\n", b"\r\n ", b"\r\n\t",
];
const ODD_STATUS: &[&[u8]] = &[
    b"http/1.1 200 OK", b"HTTP/2 200", b"HTTP/1.1  200 OK", b"HTTP/1.1 200\x85OK",
    b"HTTP/1.1\xa0200 OK", b"HTTP/1.1 200\xa0", b"HTTP 200", b"HTTP/1.1 2000", b"HTTP/1.1 20",
    b"ICY 200 OK", b"HTTP/1.1\t200 OK",
];
const CODES: &[&[u8]] = &[
    b"200", b"200", b"200", b"200", b"302", b"301", b"204", b"205", b"304", b"100", b"101",
    b"103", b"404", b"303",
];
const LENGTH_NAMES: &[&[u8]] = &[
    b"Content-Length", b"content-length", b"Content-Length ", b"Content-Length\t",
    b"Content-Length\x85", b"Content-Length\xa0", b"Content-Length\x0b", b"\xa0Content-Length",
    b" Content-Length",
];
const LENGTHS: &[&[u8]] = &[
    b"0", b"1", b"2", b"3", b"5", b"2", b"3", b"2\xa0", b"\x852", b"\xa02", b"+2", b"2,2",
    b"2,3", b"", b"02", b"\x0b2", b"99999999999999999999999",
];
const LOCATIONS: &[&[u8]] = &[
    b"/a", b"/a", b"", b"http://b.test/x", b"/\xe9", b"\xa0/a\x85", b"//c.test/", b"?q=1",
];
const CODINGS: &[&[u8]] = &[b"chunked", b"gzip", b"chunked\xa0", b"\x85chunked", b""];
const HEAD_ENDS: &[&[u8]] = &[
    b"\r\n\r\n", b"\r\n\r\n", b"\n\n", b"\r\n\n", b"\n\r\n", b"\r\r\n\r\n", b"\r\n\r\r\n",
    b"\r\n\r\r\n\r\n", b"\r\n\r", b"\r\r\n", b"\n\r\r\n\n", b"\r\r", b"\r\n\r \n", b"\r\n \r\n",
];

fn head(r: &mut Rng, out: &mut Vec<u8>) {
    if r.below(4) == 0 {
        for _ in 0..r.below(7) {
            out.extend_from_slice(r.pick(&[b"\r", b"\n", b"\r\n", b"\r", b"\n", b" ", b"x"]));
        }
    }
    if r.below(30) == 0 {
        out.extend_from_slice(r.pick(ODD_STATUS));
    } else {
        out.extend_from_slice(r.pick(&[b"HTTP/1.0 ", b"HTTP/1.1 "]));
        out.extend_from_slice(r.pick(CODES));
        out.extend_from_slice(r.pick(&[b" OK", b"", b" caf\xe9 \x85 x", b" "]));
    }
    for _ in 0..r.below(6) {
        out.extend_from_slice(r.pick(BREAKS));
        match r.below(8) {
            0 => out.extend_from_slice(r.pick(&[
                b"X: a", b"junk", b": v", b"Set-Cookie: k=v", b" folded", b"\tmore",
                b"Bad Name: 1",
            ])),
            1 | 2 => {
                out.extend_from_slice(r.pick(LENGTH_NAMES));
                out.extend_from_slice(r.pick(&[b": ", b":", b":\t"]));
                out.extend_from_slice(r.pick(LENGTHS));
            }
            3 => {
                out.extend_from_slice(r.pick(&[b"Location: ", b"location:", b"Location : "]));
                out.extend_from_slice(r.pick(LOCATIONS));
            }
            4 if r.below(3) == 0 => {
                out.extend_from_slice(b"Transfer-Encoding: ");
                out.extend_from_slice(r.pick(CODINGS));
            }
            4 => out.extend_from_slice(b"Y: \x85\xa0\xff"),
            _ => {
                for _ in 0..r.below(8) {
                    out.push(match r.below(8) {
                        0 => b':',
                        1 => b' ',
                        2 => 0x80 + r.below(128) as u8,
                        3 => r.below(32) as u8,
                        4 => b'\r',
                        5 => b'\n',
                        _ => b'a' + r.below(26) as u8,
                    });
                }
            }
        }
    }
    out.extend_from_slice(r.pick(HEAD_ENDS));
}

/// One or two heads and a body, sometimes with a few bytes damaged.
fn response(r: &mut Rng) -> Vec<u8> {
    let mut out = Vec::new();
    head(r, &mut out);
    if r.below(5) == 0 {
        head(r, &mut out);
    }
    out.extend_from_slice(r.pick(&[
        b"abcdef", b"", b"ab", b"Content-Length: 1\r\n\r\nzz", b"\r\nbody", b"\nxyz", b"\0\0\0",
    ]));
    if r.below(12) == 0 {
        for _ in 0..=r.below(3) {
            let at = r.below(out.len().max(1));
            match r.below(3) {
                0 => out.insert(at, [0, b'\r', b'\n', b' ', 0x85][r.below(5)]),
                1 if at < out.len() => {
                    out.remove(at);
                }
                _ if at < out.len() => out[at] = r.next() as u8,
                _ => {}
            }
        }
    }
    out
}

/// A redirect to a hostile target.
fn hostile_redirect(r: &mut Rng) -> Vec<u8> {
    let mut out = b"HTTP/1.0 302 F\r\nLocation: ".to_vec();
    out.extend_from_slice(r.pick(&[
        b"http://", b"//", b"/", b"", b"?", b"HTTP://", b"http://[", b"http://u@",
    ]));
    for _ in 0..r.below(14) {
        match r.below(6) {
            0 => out.push(r.next() as u8),
            1 => out.push(r.below(33) as u8),
            2 => out.extend_from_slice(r.pick(&[
                b"%0d%0a", b"\xc4\x8d\xc4\x8a", b"\x85", b"\xa0", b"\r\n ", b"\r\n\t", b"%20",
                b"\x7f",
            ])),
            3 => out.extend_from_slice(r.pick(&[
                b".", b":", b"/", b"@", b"#", b"?", b"[", b"]", b"\\", b":80", b":81",
            ])),
            _ => out.push(b'a' + r.below(26) as u8),
        }
    }
    out.extend_from_slice(b"\r\n\r\n");
    out
}

/// Every request that left is the five lines the client builds, whatever the
/// server sent.
fn check_requests(world: &World) {
    let graphic = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_graphic());
    // The host allow-list (NET05), brackets and colons for IPv6.
    let named = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_[]:".contains(&b))
    };
    for request in world.requests.iter().filter(|q| !q.is_empty()) {
        let text = std::str::from_utf8(request).expect("an ASCII request");
        let head = text.strip_suffix("\r\n\r\n").expect("a whole head");
        let lines: Vec<&str> = head.split("\r\n").collect();
        assert_eq!(lines.len(), 5, "{text:?}");
        let target = lines[0].strip_prefix("GET ").and_then(|l| l.strip_suffix(" HTTP/1.0"));
        assert!(graphic(target.expect("a request line")), "{text:?}");
        let host = lines[1].strip_prefix("Host: ").expect("Host second");
        assert!(graphic(host) && named(host), "{text:?}");
    }
    for host in &world.hosts {
        assert!(graphic(host) && named(host), "{host:?}");
    }
}

/// What a run saw: each difference by name, how often, and how many agreed.
#[derive(Debug, Default)]
pub struct Tally {
    pub agreed: usize,
    pub stricter: BTreeMap<Stricter, usize>,
}

/// `count` generated responses from `seed`. Panics, with the seed and the
/// bytes, on the first difference that has no name.
pub fn explore(seed: u64, count: usize, tally: &mut Tally) {
    let mut r = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let client = HttpClient {
        max_redirects: 0,
        ..HttpClient::new()
    };
    for case in 0..count {
        let input = response(&mut r);
        let net = Net::serving(vec![input.clone()], r.next());
        let got = client.get_with(&net, &Still, "http://a.test/d/e");
        check_requests(&net.0.borrow());
        match judge(&input, &got) {
            Ok(None) => tally.agreed += 1,
            Ok(Some(why)) => *tally.stricter.entry(why).or_default() += 1,
            Err(how) => panic!(
                "seed {seed} case {case}: {how}\ninput b\"{}\"",
                input.escape_ascii()
            ),
        }
        if case % 4 == 0 {
            let hop = hostile_redirect(&mut r);
            let net = Net::serving(vec![hop.clone(), hop], r.next());
            let _ignored = HttpClient::new().get_with(&net, &Still, "http://a.test/d/e");
            check_requests(&net.0.borrow());
        }
    }
}
