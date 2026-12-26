//! Bounded synchronous HTTP/1.0 GET and URL-encoded POST transport.
//!
//! This crate is intentionally an orchestrator. URL parsing, TCP I/O, HTTP
//! syntax, and semantic message types remain in their existing packages.
//!
//! One exchange is one connection:
//!
//! ```text
//!   client                                server
//!     │── request line, headers, body ──▶│   write_all, then flush
//!     │◀── status line, headers, body ───│   read
//!     │  drop                             │
//! ```
//!
//! The client never **half-closes** (sends FIN while still waiting to read).
//! An HTTP request says where it ends by itself: the blank line after the
//! headers, plus `Content-Length` bytes for a body. A server that sees FIN
//! early is entitled to think the client hung up, and many then drop the
//! response. See NET05.
//!
//! ## Untrusted input
//!
//! Everything the server sends is hostile until checked:
//!
//! * the response arrives in pieces of at most 8 KiB, so nothing is allocated
//!   on the strength of a declared length;
//! * head bytes (interim responses included), body bytes, redirects and `1xx`
//!   responses are all bounded;
//! * the status line and `Content-Length` must be exactly formed;
//! * one deadline covers the whole call, redirects included.
//!
//! Byte streams come through the [`Connector`] and [`Connection`] traits and
//! time through [`Clock`], so tests and other hosts can supply their own.
//! `get` and `post_form` are the exception: they use the operating system's
//! TCP stack and monotonic clock, which `required_capabilities.json` declares.

// Nothing here may panic on any input: Cargo.toml denies the lints that would.
#![forbid(unsafe_code)]

use http1::{parse_response_head, Http1ParseError};
use http_core::{BodyKind, ResponseHead};
use std::cell::Cell;
use std::fmt;
use std::net::Ipv6Addr;
use std::time::{Duration, Instant};
use tcp_client::{connect, ConnectOptions, TcpConnection, TcpError};
use url_parser::{Url, UrlError};

pub const VERSION: &str = "0.1.0";
pub const DEFAULT_USER_AGENT: &str = "Venture/0.1";
pub const DEFAULT_MAX_REDIRECTS: usize = 5;
pub const DEFAULT_MAX_HEAD_BYTES: usize = 64 * 1024;
pub const DEFAULT_MAX_BODY_BYTES: usize = 64 * 1024 * 1024;
pub const DEFAULT_MAX_INTERIM_RESPONSES: usize = 8;
pub const DEFAULT_TOTAL_TIMEOUT: Duration = Duration::from_secs(300);

// Upper bounds on the configuration itself, so that no setting turns a limit
// off (CWE-400, CWE-789). `HttpClient::validate` enforces them.
pub const MAX_HEAD_LIMIT: usize = 1024 * 1024;
pub const MAX_BODY_LIMIT: usize = 1024 * 1024 * 1024;
pub const MAX_REDIRECT_LIMIT: usize = 20;
pub const MAX_INTERIM_LIMIT: usize = 32;
pub const MAX_TIMEOUT: Duration = Duration::from_secs(60 * 60);
pub const MAX_BUFFER_SIZE: usize = 1024 * 1024;
pub const MAX_USER_AGENT_BYTES: usize = 1024;
/// Longest URL the client requests, whether given or redirected to.
pub const MAX_URL_BYTES: usize = 64 * 1024;

/// Most bytes tolerated ahead of the status line, as Chromium's
/// `HttpUtil::LocateStartOfStatusLine` does. Only CR and LF are tolerated.
const STATUS_SLOP: usize = 4;
/// Length of `HTTP/1.1 200`, the part of a status line that must be exact.
const STATUS_CODE_END: usize = 12;

/// Most bytes the client asks a [`Connection`] for at once.
const READ_SIZE: usize = 8 * 1024;

/// The only operations the client needs from a byte stream.
///
/// There is deliberately no shutdown method: code written against this trait
/// cannot half-close. The stream is closed by dropping it.
///
/// There is also one read, and it returns what has arrived: a read that waited
/// for a line or a length could be fed one byte at a time and never come back
/// to the deadline check.
pub trait Connection {
    /// Queue all of `data` for sending.
    fn write_all(&mut self, data: &[u8]) -> Result<(), TcpError>;
    /// Send everything queued. The client calls this before its first read.
    fn flush(&mut self) -> Result<(), TcpError>;
    /// Return some of the bytes that have arrived, at most `max_bytes`,
    /// blocking only until there is at least one. Empty means end of stream.
    fn read_chunk(&mut self, max_bytes: usize) -> Result<Vec<u8>, TcpError>;
}

/// Opens one [`Connection`] per request (and per redirect hop).
pub trait Connector {
    fn connect(
        &self,
        host: &str,
        port: u16,
        options: &ConnectOptions,
    ) -> Result<Box<dyn Connection>, TcpError>;
}

/// A monotonic clock, for the overall deadline.
pub trait Clock {
    /// Time since any fixed origin. It should not go backwards. If it does,
    /// the backward step costs nothing, and every forward step still counts,
    /// one that only wins back the lost time included.
    fn now(&self) -> Duration;
}

/// Counts the work of reading response heads, so that a test can hold it
/// linear in what arrived (CWE-407). A wall clock is too noisy for that, and
/// counting allocations misses a loop that allocates nothing.
///
/// Every pass the head reader makes over buffered bytes reports their number:
/// the search for the next line end, and the look at each finished line. The
/// later, single passes (the NUL check, the rewrite of the head and the shared
/// parser) are not counted. Nothing is read back, so a meter cannot change
/// what the client does.
pub trait WorkMeter {
    /// `bytes` of a head have just been looked at.
    fn scanned(&self, bytes: usize);
}

/// The meter of every call that is not being measured: it does nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoMeter;

impl WorkMeter for NoMeter {
    fn scanned(&self, _bytes: usize) {}
}

/// What a call borrows from its caller.
struct Io<'a> {
    connector: &'a dyn Connector,
    clock: &'a dyn Clock,
    meter: &'a dyn WorkMeter,
}

/// The operating system's monotonic clock, used by [`HttpClient::get`] and
/// [`HttpClient::post_form`].
#[derive(Debug, Clone, Copy)]
pub struct SystemClock {
    origin: Instant,
}

impl Default for SystemClock {
    fn default() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Duration {
        self.origin.elapsed()
    }
}

/// The `tcp-client` implementation, used by [`HttpClient::get`] and
/// [`HttpClient::post_form`].
#[derive(Debug, Clone, Copy, Default)]
pub struct TcpConnector;

impl Connector for TcpConnector {
    fn connect(
        &self,
        host: &str,
        port: u16,
        options: &ConnectOptions,
    ) -> Result<Box<dyn Connection>, TcpError> {
        let connection = connect(host, port, options.clone())?;
        Ok(Box::new(connection))
    }
}

/// A plain delegation: each method is the `TcpConnection` method of the
/// same name.
impl Connection for TcpConnection {
    fn write_all(&mut self, data: &[u8]) -> Result<(), TcpError> {
        TcpConnection::write_all(self, data)
    }
    fn flush(&mut self) -> Result<(), TcpError> {
        TcpConnection::flush(self)
    }
    fn read_chunk(&mut self, max_bytes: usize) -> Result<Vec<u8>, TcpError> {
        TcpConnection::read_chunk(self, max_bytes)
    }
}

/// A complete HTTP response plus the final URL after redirects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub final_url: String,
    pub head: ResponseHead,
    pub body: Vec<u8>,
}

/// Configuration for one-request-per-connection HTTP/1.0 GETs.
#[derive(Debug, Clone)]
pub struct HttpClient {
    pub connect_options: ConnectOptions,
    pub max_redirects: usize,
    pub max_head_bytes: usize,
    pub max_body_bytes: usize,
    pub user_agent: String,
    /// Most `1xx` interim responses accepted before one final response.
    pub max_interim_responses: usize,
    /// Deadline for one call, redirects included. It is checked between
    /// operations, and each socket timeout is cut to the time left before
    /// connecting, but it is not a hard bound. An operation under way can
    /// overrun it:
    ///
    /// * connect: name resolution has no timeout, and `tcp-client` gives
    ///   every resolved address the full connect timeout in turn;
    /// * write and flush: the write timeout restarts after each partial
    ///   write, so a peer that keeps accepting a few bytes can stretch one
    ///   write to about one write timeout per byte of the request;
    /// * read: by at most one read timeout.
    pub total_timeout: Duration,
}

impl Default for HttpClient {
    fn default() -> Self {
        Self {
            connect_options: ConnectOptions::default(),
            max_redirects: DEFAULT_MAX_REDIRECTS,
            max_head_bytes: DEFAULT_MAX_HEAD_BYTES,
            max_body_bytes: DEFAULT_MAX_BODY_BYTES,
            user_agent: DEFAULT_USER_AGENT.to_string(),
            max_interim_responses: DEFAULT_MAX_INTERIM_RESPONSES,
            total_timeout: DEFAULT_TOTAL_TIMEOUT,
        }
    }
}

impl HttpClient {
    pub fn new() -> Self {
        Self::default()
    }

    /// Perform an HTTP/1.0 GET, following relative or absolute 301/302
    /// redirects up to `max_redirects`, over TCP.
    pub fn get(&self, url: &str) -> Result<HttpResponse, HttpClientError> {
        self.get_with(&TcpConnector, &SystemClock::default(), url)
    }

    /// As [`get`](Self::get), over connections opened by `connector`. The
    /// connector sees the host and port of every hop before anything is sent,
    /// so it is also where a caller refuses destinations.
    pub fn get_with(
        &self,
        connector: &dyn Connector,
        clock: &dyn Clock,
        url: &str,
    ) -> Result<HttpResponse, HttpClientError> {
        self.get_metered_with(connector, clock, &NoMeter, url)
    }

    /// As [`get_with`](Self::get_with), reporting the head reader's work to
    /// `meter`.
    pub fn get_metered_with(
        &self,
        connector: &dyn Connector,
        clock: &dyn Clock,
        meter: &dyn WorkMeter,
        url: &str,
    ) -> Result<HttpResponse, HttpClientError> {
        let io = Io {
            connector,
            clock,
            meter,
        };
        self.request(&io, url, "GET", None, &[])
    }

    pub fn post_form(&self, url: &str, body: &[u8]) -> Result<HttpResponse, HttpClientError> {
        self.post_form_with(&TcpConnector, &SystemClock::default(), url, body)
    }

    /// As [`post_form`](Self::post_form), over connections opened by
    /// `connector`.
    pub fn post_form_with(
        &self,
        connector: &dyn Connector,
        clock: &dyn Clock,
        url: &str,
        body: &[u8],
    ) -> Result<HttpResponse, HttpClientError> {
        let io = Io {
            connector,
            clock,
            meter: &NoMeter,
        };
        self.request(
            &io,
            url,
            "POST",
            Some("application/x-www-form-urlencoded"),
            body,
        )
    }

    /// Refuse a configuration that would disable a limit. Every public field
    /// is checked before anything else happens.
    pub fn validate(&self) -> Result<(), HttpClientError> {
        let options = &self.connect_options;
        let timeout = |value: Duration| !value.is_zero() && value <= MAX_TIMEOUT;
        let checks = [
            ("max_redirects", self.max_redirects <= MAX_REDIRECT_LIMIT),
            (
                "max_head_bytes",
                (1..=MAX_HEAD_LIMIT).contains(&self.max_head_bytes),
            ),
            ("max_body_bytes", self.max_body_bytes <= MAX_BODY_LIMIT),
            (
                "max_interim_responses",
                self.max_interim_responses <= MAX_INTERIM_LIMIT,
            ),
            ("user_agent", self.user_agent.len() <= MAX_USER_AGENT_BYTES),
            ("total_timeout", timeout(self.total_timeout)),
            ("connect_timeout", timeout(options.connect_timeout)),
            ("read_timeout", options.read_timeout.is_some_and(timeout)),
            ("write_timeout", options.write_timeout.is_some_and(timeout)),
            (
                "buffer_size",
                (1..=MAX_BUFFER_SIZE).contains(&options.buffer_size),
            ),
        ];
        match checks.iter().find(|(_, ok)| !ok) {
            Some(&(field, _)) => Err(HttpClientError::InvalidConfig { field }),
            None => Ok(()),
        }
    }

    fn request(
        &self,
        io: &Io<'_>,
        url: &str,
        method: &str,
        content_type: Option<&str>,
        body: &[u8],
    ) -> Result<HttpResponse, HttpClientError> {
        self.validate()?;
        let start = io.clock.now();
        let deadline = Deadline {
            clock: io.clock,
            limit: self.total_timeout,
            spent: Cell::new(Duration::ZERO),
            last: Cell::new(start),
        };
        check_url_length(url)?;
        let mut current = Url::parse(url).map_err(HttpClientError::Url)?;
        let mut redirects_followed = 0;
        let mut method = method;
        let mut content_type = content_type;
        let mut body = body;

        loop {
            let response = self.request_once(
                io,
                &deadline,
                &current,
                method,
                content_type,
                body,
            )?;
            let is_redirect = matches!(response.head.status, 301 | 302);
            // An empty Location is no redirect, as in Chromium's
            // `HttpResponseHeaders::IsRedirect`.
            let Some(location) = response.head.header("Location").filter(|v| !v.is_empty())
            else {
                return Ok(response);
            };
            if !is_redirect {
                return Ok(response);
            }
            if redirects_followed >= self.max_redirects {
                return Err(HttpClientError::TooManyRedirects {
                    limit: self.max_redirects,
                });
            }

            let location = escape_non_ascii(location);
            check_url_length(&location)?;
            current = current.resolve(&location).map_err(HttpClientError::Url)?;
            // A short relative reference against a long base can pass it.
            check_url_length(&current.to_url_string())?;
            redirects_followed = redirects_followed.saturating_add(1);
            // Historical 301/302 behavior converts a submitted POST into GET.
            method = "GET";
            content_type = None;
            body = &[];
        }
    }

    fn request_once(
        &self,
        io: &Io<'_>,
        deadline: &Deadline<'_>,
        url: &Url,
        method: &str,
        content_type: Option<&str>,
        body: &[u8],
    ) -> Result<HttpResponse, HttpClientError> {
        validate_url(url)?;
        validate_header_value("User-Agent", &self.user_agent)?;
        let host = url
            .host
            .as_deref()
            .filter(|host| !host.is_empty())
            .ok_or(HttpClientError::MissingHost)?;
        let port = url.effective_port().ok_or(HttpClientError::MissingPort)?;
        let target = request_target(url);
        validate_request_target(&target)?;
        let host_header = host_header(url, host, port);
        validate_host(host)?;
        let payload_headers = content_type.map_or_else(String::new, |content_type| {
            format!(
                "Content-Type: {content_type}\r\nContent-Length: {}\r\n",
                body.len()
            )
        });
        let request = format!(
            "{method} {target} HTTP/1.0\r\n\
             Host: {host_header}\r\n\
             User-Agent: {}\r\n\
             Accept: */*\r\n\
             {payload_headers}\
             Connection: close\r\n\
             \r\n",
            self.user_agent
        );

        // No socket operation may wait longer than the whole call has left.
        let remaining = deadline.remaining()?;
        let mut options = self.connect_options.clone();
        options.connect_timeout = options.connect_timeout.min(remaining);
        options.read_timeout = options.read_timeout.map(|limit| limit.min(remaining));
        options.write_timeout = options.write_timeout.map(|limit| limit.min(remaining));

        let mut connection = io
            .connector
            .connect(host, port, &options)
            .map_err(HttpClientError::Tcp)?;
        deadline.remaining()?;
        connection
            .write_all(request.as_bytes())
            .map_err(HttpClientError::Tcp)?;
        if !body.is_empty() {
            deadline.remaining()?;
            connection.write_all(body).map_err(HttpClientError::Tcp)?;
        }
        // Flush, do not shut down: the write half stays open until the
        // response has been read and the connection is dropped.
        deadline.remaining()?;
        connection.flush().map_err(HttpClientError::Tcp)?;

        let mut incoming = Incoming {
            connection: connection.as_mut(),
            deadline,
            meter: io.meter,
            buffered: Vec::new(),
        };
        let parsed = self.read_final_head(&mut incoming)?;
        let body = incoming.body(&parsed.body_kind, self.max_body_bytes)?;

        Ok(HttpResponse {
            final_url: url.to_url_string(),
            head: parsed.head,
            body,
        })
    }

    /// Read heads until one is final.
    ///
    /// RFC 9110 §15.2: a client must be able to read one or more `1xx`
    /// responses ahead of the final one, and may ignore those it did not ask
    /// for. `101 Switching Protocols` is different: the bytes after it belong
    /// to another protocol, and we never send `Upgrade`, so it is an error.
    /// All heads of one exchange share `max_head_bytes`.
    fn read_final_head(
        &self,
        incoming: &mut Incoming<'_>,
    ) -> Result<http1::ParsedResponseHead, HttpClientError> {
        let mut head_budget = self.max_head_bytes;
        let mut interim = 0;
        loop {
            let bytes = incoming
                .head(head_budget)
                .map_err(|error| match error {
                    HttpClientError::ResponseHeadTooLarge { .. } => {
                        HttpClientError::ResponseHeadTooLarge {
                            limit: self.max_head_bytes,
                        }
                    }
                    other => other,
                })?;
            head_budget = head_budget.saturating_sub(bytes.len());
            let parsed = parse_head(&bytes)?;
            match parsed.head.status {
                101 => return Err(HttpClientError::UnsupportedProtocolSwitch),
                100..=199 => {
                    if interim == self.max_interim_responses {
                        return Err(HttpClientError::TooManyInterimResponses {
                            limit: self.max_interim_responses,
                        });
                    }
                    interim = interim.saturating_add(1);
                }
                _ => return Ok(parsed),
            }
        }
    }
}

/// Perform a GET with [`HttpClient::default`].
pub fn get(url: &str) -> Result<HttpResponse, HttpClientError> {
    HttpClient::new().get(url)
}

#[derive(Debug)]
pub enum HttpClientError {
    Url(UrlError),
    Tcp(TcpError),
    Http(Http1ParseError),
    UnsupportedScheme(String),
    UnsupportedCredentials,
    MissingHost,
    MissingPort,
    InvalidRequestTarget,
    InvalidHeaderValue { name: &'static str },
    IncompleteResponseHead,
    ResponseHeadTooLarge { limit: usize },
    ResponseBodyTooLarge { limit: usize },
    UnsupportedBodyFraming(BodyKind),
    TooManyRedirects { limit: usize },
    /// Two `Location` headers that differ, on any response
    /// (Chromium's `ERR_RESPONSE_HEADERS_MULTIPLE_LOCATION`).
    MultipleLocation,
    /// A NUL byte anywhere in a response head, interim ones included.
    /// Chromium refuses the whole response (`HttpResponseHeaders::TryToCreate`).
    NulInResponseHead,
    /// A public field of [`HttpClient`] is out of range.
    InvalidConfig { field: &'static str },
    UrlTooLong { limit: usize },
    /// The status line is not `HTTP/1.x` and a status from 100 to 599.
    InvalidStatusLine,
    /// `Content-Length` is not all digits, or repeats with another value.
    InvalidContentLength,
    UnsupportedProtocolSwitch,
    TooManyInterimResponses { limit: usize },
    /// A [`Connection`] returned more bytes than it was asked for.
    TransportOverrun { requested: usize, returned: usize },
    DeadlineExceeded { limit: Duration },
    /// A `Transfer-Encoding` other than `chunked`, on a body that would
    /// otherwise be read until end of stream.
    UnsupportedTransferCoding,
    /// The allocator refused to grow the response buffer to `bytes`.
    OutOfMemory { bytes: usize },
}

impl fmt::Display for HttpClientError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Url(error) => write!(formatter, "URL error: {error}"),
            Self::Tcp(error) => write!(formatter, "TCP error: {error}"),
            Self::Http(error) => write!(formatter, "HTTP response error: {error}"),
            Self::UnsupportedScheme(scheme) => {
                write!(formatter, "unsupported URL scheme: {scheme}")
            }
            Self::UnsupportedCredentials => {
                formatter.write_str("userinfo credentials are not supported")
            }
            Self::MissingHost => formatter.write_str("HTTP URL is missing a host"),
            Self::MissingPort => formatter.write_str("HTTP URL has no effective port"),
            Self::InvalidRequestTarget => {
                formatter.write_str("HTTP request target contains unsafe characters")
            }
            Self::InvalidHeaderValue { name } => {
                write!(formatter, "{name} contains unsafe control characters")
            }
            Self::IncompleteResponseHead => formatter.write_str("incomplete HTTP response head"),
            Self::ResponseHeadTooLarge { limit } => {
                write!(formatter, "HTTP response head exceeds {limit} bytes")
            }
            Self::ResponseBodyTooLarge { limit } => {
                write!(formatter, "HTTP response body exceeds {limit} bytes")
            }
            Self::UnsupportedBodyFraming(kind) => {
                write!(
                    formatter,
                    "unsupported HTTP response body framing: {kind:?}"
                )
            }
            Self::TooManyRedirects { limit } => {
                write!(formatter, "HTTP redirect limit exceeded ({limit})")
            }
            Self::MultipleLocation => formatter.write_str("conflicting Location headers"),
            Self::NulInResponseHead => formatter.write_str("NUL byte in the HTTP response head"),
            Self::InvalidConfig { field } => {
                write!(formatter, "HTTP client setting {field} is out of range")
            }
            Self::UrlTooLong { limit } => write!(formatter, "URL exceeds {limit} bytes"),
            Self::InvalidStatusLine => formatter.write_str("invalid HTTP response status line"),
            Self::InvalidContentLength => {
                formatter.write_str("invalid or conflicting Content-Length")
            }
            Self::UnsupportedProtocolSwitch => {
                formatter.write_str("server switched protocols without being asked")
            }
            Self::TooManyInterimResponses { limit } => {
                write!(formatter, "more than {limit} interim HTTP responses")
            }
            Self::TransportOverrun {
                requested,
                returned,
            } => write!(
                formatter,
                "transport returned {returned} bytes for a {requested}-byte read"
            ),
            Self::DeadlineExceeded { limit } => {
                write!(formatter, "HTTP request exceeded its {limit:?} deadline")
            }
            Self::UnsupportedTransferCoding => {
                formatter.write_str("unsupported HTTP transfer coding")
            }
            Self::OutOfMemory { bytes } => {
                write!(formatter, "cannot allocate {bytes} bytes for the response")
            }
        }
    }
}

impl std::error::Error for HttpClientError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Tcp(error) => Some(error),
            Self::Http(error) => Some(error),
            _ => None,
        }
    }
}

fn check_url_length(url: &str) -> Result<(), HttpClientError> {
    if url.len() > MAX_URL_BYTES {
        return Err(HttpClientError::UrlTooLong {
            limit: MAX_URL_BYTES,
        });
    }
    Ok(())
}

fn validate_url(url: &Url) -> Result<(), HttpClientError> {
    if url.scheme != "http" {
        return Err(HttpClientError::UnsupportedScheme(url.scheme.clone()));
    }
    if url.userinfo.is_some() {
        return Err(HttpClientError::UnsupportedCredentials);
    }
    // The fragment is never sent but comes back in `final_url`. The WHATWG URL
    // parser would strip tab and newline and percent-encode the other C0
    // controls and DEL; we do not rewrite URLs, so we refuse them.
    if url
        .fragment
        .as_deref()
        .is_some_and(|fragment| fragment.bytes().any(|byte| byte.is_ascii_control()))
    {
        return Err(HttpClientError::InvalidRequestTarget);
    }
    Ok(())
}

fn validate_header_value(name: &'static str, value: &str) -> Result<(), HttpClientError> {
    if value.bytes().any(|byte| !(b' '..=b'~').contains(&byte)) {
        return Err(HttpClientError::InvalidHeaderValue { name });
    }
    Ok(())
}

/// The host as it goes to the connector and into `Host`: an allow-list.
///
/// | host | rule |
/// |------|------|
/// | a name or an IPv4 address | only `A-Z a-z 0-9 . - _` |
/// | `[...]` | the inside is an IPv6 address |
///
/// `_` is not a hostname character, but real names carry it and Chromium takes
/// it. Refusing only what looks dangerous is not enough, because resolvers
/// read more than hostnames: glibc honours DNS presentation escapes, so
/// `git\hub.com` and `git\104ub.com` both resolve as `github.com`, and a
/// connector that blocks a destination by name would not recognise it.
///
/// The port is a number by the time it is added, so checking the host covers
/// the whole `Host` value.
fn validate_host(host: &str) -> Result<(), HttpClientError> {
    let allowed = match host.strip_prefix('[') {
        Some(rest) => rest
            .strip_suffix(']')
            .is_some_and(|inside| inside.parse::<Ipv6Addr>().is_ok()),
        None => host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_')),
    };
    if !allowed {
        return Err(HttpClientError::InvalidHeaderValue { name: "Host" });
    }
    Ok(())
}

/// Chromium's `base::EscapeNonASCII` on a `Location`: every byte from 0x80 up
/// is percent-encoded. A header value holds one `char` per byte (see
/// `push_text`), so the code point is the byte.
fn escape_non_ascii(location: &str) -> String {
    let mut out = String::with_capacity(location.len());
    for c in location.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            out.push_str(&format!("%{:02X}", u32::from(c)));
        }
    }
    out
}

fn validate_request_target(target: &str) -> Result<(), HttpClientError> {
    if target.bytes().any(|byte| !byte.is_ascii_graphic()) {
        return Err(HttpClientError::InvalidRequestTarget);
    }
    Ok(())
}

fn request_target(url: &Url) -> String {
    let mut target = if url.path.is_empty() {
        "/".to_string()
    } else {
        url.path.clone()
    };
    if let Some(query) = &url.query {
        target.push('?');
        target.push_str(query);
    }
    target
}

fn host_header(url: &Url, host: &str, port: u16) -> String {
    if url.port.is_some() && port != 80 {
        format!("{host}:{port}")
    } else {
        host.to_string()
    }
}

/// The one deadline of a call.
struct Deadline<'a> {
    clock: &'a dyn Clock,
    limit: Duration,
    /// The sum of every forward step the clock has shown.
    spent: Cell<Duration>,
    /// The previous reading.
    last: Cell<Duration>,
}

impl Deadline<'_> {
    /// Time left, or the error once there is none.
    fn remaining(&self) -> Result<Duration, HttpClientError> {
        // A step back costs nothing, returns nothing, and the time after it
        // counts at once.
        let now = self.clock.now();
        let step = now.saturating_sub(self.last.replace(now));
        let spent = self.spent.get().saturating_add(step);
        self.spent.set(spent);
        match self.limit.checked_sub(spent) {
            Some(left) if !left.is_zero() => Ok(left),
            _ => Err(HttpClientError::DeadlineExceeded { limit: self.limit }),
        }
    }
}

/// The receiving half of one exchange: the connection, and whatever it has
/// delivered that has not been consumed yet (never more than one read).
struct Incoming<'a> {
    connection: &'a mut dyn Connection,
    deadline: &'a Deadline<'a>,
    meter: &'a dyn WorkMeter,
    buffered: Vec<u8>,
}

impl Incoming<'_> {
    /// One bounded read. Empty means end of stream.
    fn read(&mut self, size: usize) -> Result<Vec<u8>, HttpClientError> {
        self.deadline.remaining()?;
        let chunk = self
            .connection
            .read_chunk(size)
            .map_err(HttpClientError::Tcp)?;
        if chunk.len() > size {
            return Err(HttpClientError::TransportOverrun {
                requested: size,
                returned: chunk.len(),
            });
        }
        Ok(chunk)
    }

    /// Consume one response head, through its blank line, of at most `limit`
    /// bytes.
    fn head(&mut self, limit: usize) -> Result<Vec<u8>, HttpClientError> {
        let too_large = HttpClientError::ResponseHeadTooLarge { limit };
        // Everything before `line_start` is complete lines; nothing before
        // `scanned` is a newline still to be looked at.
        let (mut line_start, mut scanned) = (0, 0);
        // Whether a line with text has been seen: blank lines before it, within
        // `STATUS_SLOP` bytes, do not end the head.
        let mut started = false;
        loop {
            loop {
                let rest = self.buffered.get(scanned..).unwrap_or_default();
                let found = rest.iter().position(|&b| b == b'\n');
                // The search stops at the LF it finds, or takes all of `rest`.
                self.meter
                    .scanned(found.map_or(rest.len(), |at| at.saturating_add(1)));
                let Some(found) = found else {
                    break;
                };
                let end = scanned.saturating_add(found).saturating_add(1);
                if end > limit {
                    return Err(too_large);
                }
                let line = self.buffered.get(line_start..end).unwrap_or_default();
                self.meter.scanned(line.len());
                if line == b"\n" || line == b"\r\n" {
                    if started || end > STATUS_SLOP {
                        return Ok(self.buffered.drain(..end).collect());
                    }
                } else if line.iter().any(|&b| !matches!(b, b'\r' | b'\n')) {
                    started = true;
                }
                line_start = end;
                scanned = end;
            }
            scanned = self.buffered.len();
            // Another byte is needed, and it would be over the limit.
            if self.buffered.len() >= limit {
                return Err(too_large);
            }
            let chunk = self.read(READ_SIZE)?;
            if chunk.is_empty() {
                return Err(HttpClientError::IncompleteResponseHead);
            }
            append(&mut self.buffered, &chunk)?;
        }
    }

    fn body(&mut self, kind: &BodyKind, max: usize) -> Result<Vec<u8>, HttpClientError> {
        let too_large = HttpClientError::ResponseBodyTooLarge { limit: max };
        let mut body = std::mem::take(&mut self.buffered);
        match *kind {
            BodyKind::None => body.clear(),
            BodyKind::ContentLength(length) => {
                if length > max {
                    return Err(too_large);
                }
                // The buffer grows with the bytes that arrive; the declared
                // length allocates nothing (CWE-789).
                body.truncate(length);
                while body.len() < length {
                    let chunk = self.read(READ_SIZE.min(length.saturating_sub(body.len())))?;
                    if chunk.is_empty() {
                        return Err(HttpClientError::Tcp(TcpError::UnexpectedEof {
                            expected: length,
                            received: body.len(),
                        }));
                    }
                    append(&mut body, &chunk)?;
                }
            }
            BodyKind::UntilEof => loop {
                if body.len() > max {
                    return Err(too_large);
                }
                // With no room left, one more byte tells EOF from overflow.
                let chunk = self.read(READ_SIZE.min(max.saturating_sub(body.len())).max(1))?;
                if chunk.is_empty() {
                    break;
                }
                append(&mut body, &chunk)?;
            },
            BodyKind::Chunked => {
                return Err(HttpClientError::UnsupportedBodyFraming(BodyKind::Chunked))
            }
        }
        Ok(body)
    }
}

/// Grow a response buffer. Its size follows what the server sends, so a
/// refusal is an error to report, not a reason to abort.
fn append(buffer: &mut Vec<u8>, chunk: &[u8]) -> Result<(), HttpClientError> {
    buffer
        .try_reserve(chunk.len())
        .map_err(|_| HttpClientError::OutOfMemory {
            bytes: buffer.len().saturating_add(chunk.len()),
        })?;
    buffer.extend_from_slice(chunk);
    Ok(())
}

/// The shared parser's errors quote the line they refused. That line is the
/// server's bytes, perhaps a cookie or a stray piece of body, and errors end up
/// in logs (CWE-209). Keep the variant, drop the quotation.
fn redact(error: Http1ParseError) -> Http1ParseError {
    use Http1ParseError as E;
    match error {
        E::InvalidStartLine(_) => E::InvalidStartLine(String::new()),
        E::InvalidHeader(_) => E::InvalidHeader(String::new()),
        E::InvalidVersion(_) => E::InvalidVersion(String::new()),
        E::InvalidStatus(_) => E::InvalidStatus(String::new()),
        E::InvalidContentLength(_) => E::InvalidContentLength(String::new()),
        other @ (E::IncompleteHead | E::InvalidHeadEncoding) => other,
    }
}

/// The head with one spelling for everything a browser tolerates, so that the
/// shared parser, the framing checks and the caller all read the same headers
/// (CWE-444). The rules follow Chromium (NET05 has the parity table) and, where
/// NET05 says so, RFC 9112.
///
/// Where the head **ends** is decided before this, by `Incoming::head`: at the
/// first empty line, a line ending at LF with or without one CR before it
/// (Chromium's `HttpUtil::LocateEndOfHeaders`). Here the head is cut into
/// **lines** as Chromium's `HttpUtil::AssembleRawHeaders` cuts it:
///
/// * Up to `STATUS_SLOP` bytes of CR and LF before the status line are skipped.
/// * Every CR and every LF ends a line, alone or together; empty pieces are
///   ignored, so they neither end the head nor close the header above.
/// * A line that starts with SP or HTAB continues the header above it: the
///   break and the indent become one SP, so a continuation can lengthen a value
///   but never name a header. With no header above it, it is dropped.
/// * SP and HTAB before the colon are removed:
///   `Content-Length : 2` is a `Content-Length` to framing and caller alike.
/// * A name that is then not a token is dropped with its continuations, so that
///   no looser trimming can turn it into one.
/// * A line with no colon, or nothing before it, is skipped with its
///   continuations. It names no header.
/// * A head holding NUL never gets here: `parse_head` refuses it. Other control
///   bytes are kept, as Chromium keeps them and RFC 9110 §5.5 permits.
/// * Every byte of a value or reason is one `char` with the same code point
///   (ISO-8859-1), so no byte is refused or replaced for its encoding.
///
/// The result has exactly one empty line, its last, so the shared parser cannot
/// disagree with the reader about where the head ends.
fn normalize(head: &[u8]) -> Vec<u8> {
    let blank = |byte: &u8| matches!(byte, b' ' | b'\t');
    let newline = |byte: &u8| matches!(byte, b'\r' | b'\n');
    let slop = head
        .iter()
        .take(STATUS_SLOP)
        .take_while(|&byte| newline(byte))
        .count();
    let head = head.get(slop..).unwrap_or_default();
    // Too many blank lines: there is no status line where one is looked for.
    if head.first().is_none_or(newline) {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(head.len());
    let mut lines = head.split(newline).filter(|line| !line.is_empty());
    if let Some(status) = lines.next() {
        // Up to the status code nothing is rewritten: it must be exact.
        let (code, reason) = status.split_at(status.len().min(STATUS_CODE_END));
        push_text(&mut out, code);
        push_text(&mut out, reason);
        out.extend_from_slice(b"\r\n");
    }
    // Whether the last line written is a header that a fold may continue.
    let mut open = false;
    for line in lines {
        if line.first().is_some_and(blank) {
            if open {
                let indent = line.iter().take_while(|&byte| blank(byte)).count();
                out.truncate(out.len().saturating_sub(2));
                out.push(b' ');
                push_text(&mut out, line.get(indent..).unwrap_or_default());
                out.extend_from_slice(b"\r\n");
            }
            continue;
        }
        open = false;
        let Some(colon) = line.iter().position(|&byte| byte == b':') else {
            continue;
        };
        let (mut name, rest) = line.split_at(colon);
        while let Some((last, front)) = name.split_last() {
            if !blank(last) {
                break;
            }
            name = front;
        }
        if name.is_empty() || !name.iter().all(|&byte| is_token_byte(byte)) {
            continue;
        }
        open = true;
        out.extend_from_slice(name);
        push_text(&mut out, rest);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b"\r\n");
    out
}

/// Append `bytes` as UTF-8, one `char` per byte (ISO-8859-1).
fn push_text(out: &mut Vec<u8>, bytes: &[u8]) {
    let mut utf8 = [0; 4];
    for &byte in bytes {
        out.extend_from_slice(char::from(byte).encode_utf8(&mut utf8).as_bytes());
    }
}

/// `tchar` of RFC 9110 §5.6.2.
fn is_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
}

/// Parse a head and hold it to what the shared parser is lenient about.
fn parse_head(bytes: &[u8]) -> Result<http1::ParsedResponseHead, HttpClientError> {
    // As Chromium's `HttpResponseHeaders::TryToCreate`: the whole head, names
    // and status line included.
    if bytes.contains(&0) {
        return Err(HttpClientError::NulInResponseHead);
    }
    let head = normalize(bytes);
    if head.is_empty() {
        return Err(HttpClientError::InvalidStatusLine);
    }
    let mut parsed = parse_response_head(&head)
        .map_err(|error| HttpClientError::Http(redact(error)))?;

    // `HTTP/1.x SP 3DIGIT`, then a space or the end of the line.
    let well_formed = matches!(
        head.as_slice(),
        [b'H', b'T', b'T', b'P', b'/', b'1', b'.', minor, b' ', a, b, c, end, ..]
            if [minor, a, b, c].iter().all(|byte| byte.is_ascii_digit())
                && matches!(end, b' ' | b'\r' | b'\n')
    );
    if !well_formed || !(100..=599).contains(&parsed.head.status) {
        return Err(HttpClientError::InvalidStatusLine);
    }

    // RFC 9112 §6.3: digits only, and every repeat identical (CWE-444).
    let mut lengths = parsed
        .head
        .headers
        .iter()
        .filter(|header| header.name.eq_ignore_ascii_case("Content-Length"))
        .map(|header| header.value.as_str());
    if let Some(first) = lengths.next() {
        if first.is_empty()
            || !first.bytes().all(|byte| byte.is_ascii_digit())
            || lengths.any(|other| other != first)
        {
            return Err(HttpClientError::InvalidContentLength);
        }
    }
    // Chromium's `HeadersContainMultipleCopiesOfField`: repeats must agree.
    let mut locations = parsed
        .head
        .headers
        .iter()
        .filter(|header| header.name.eq_ignore_ascii_case("Location"))
        .map(|header| header.value.as_str());
    if let Some(first) = locations.next() {
        if locations.any(|other| other != first) {
            return Err(HttpClientError::MultipleLocation);
        }
    }
    // `205 Reset Content` has no body, whatever it declares, as in Chromium's
    // `HttpStreamParser::CalculateResponseBodySize`. Set before the coding is
    // looked at, so that a 205 is treated as a 204 is.
    if parsed.head.status == 205 {
        parsed.body_kind = BodyKind::None;
    }
    // Two framings at once is how responses are smuggled (RFC 9112 §6.3).
    if parsed.head.header("Transfer-Encoding").is_some() {
        if parsed.head.header("Content-Length").is_some() {
            return Err(HttpClientError::InvalidContentLength);
        }
        if parsed.body_kind == BodyKind::UntilEof {
            return Err(HttpClientError::UnsupportedTransferCoding);
        }
    }
    Ok(parsed)
}
