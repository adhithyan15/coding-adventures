//! Embeddable HTTP/1 server primitive built on `tcp-runtime`.
//!
//! The TCP runtime owns sockets and native readiness. This crate owns HTTP/1
//! request framing and response serialization, then hands complete requests to
//! an application callback. Language bridges can later expose the callback as a
//! Rack-like entry point without making the lower TCP runtime HTTP-aware.

use std::fmt;
use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::Arc;

use embeddable_tcp_server::{EmbeddableTcpServer, EmbeddableTcpServerOptions, TcpMailboxFrame};
use generic_job_protocol::{JobRequest, JobResult};
use http1::{parse_request_head, Http1ParseError, ParsedRequestHead};
use http_core::{BodyKind, Header, RequestHead};
pub use tcp_runtime::ConnectionPolicy;
use tcp_runtime::{
    PlatformError, ShardedStopHandle, ShardedTcpRuntime, TcpConnectionInfo, TcpHandlerResult,
    TcpRuntime, TcpRuntimeOptions,
};

pub const VERSION: &str = "0.1.0";

const DEFAULT_MAX_REQUEST_HEAD_BYTES: usize = 16 * 1024;
const DEFAULT_MAX_REQUEST_BODY_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct HttpServerOptions {
    pub tcp: TcpRuntimeOptions,
    pub max_request_head_bytes: usize,
    pub max_request_body_bytes: usize,
}

impl Default for HttpServerOptions {
    fn default() -> Self {
        Self {
            tcp: TcpRuntimeOptions::default(),
            max_request_head_bytes: DEFAULT_MAX_REQUEST_HEAD_BYTES,
            max_request_body_bytes: DEFAULT_MAX_REQUEST_BODY_BYTES,
        }
    }
}

/// What to do with a request before its body is read: `Some` refuses it (and
/// closes the connection), `None` lets it in.
pub type HeadCheck =
    Arc<dyn Fn(&TcpConnectionInfo, &RequestHead) -> Option<HttpResponse> + Send + Sync>;

/// Builds the reply for a request the server refuses by itself.
pub type ErrorResponder = Arc<dyn Fn(&HttpServerError) -> HttpResponse + Send + Sync>;

/// How strict to be with a request. The default is the behaviour this crate
/// has always had; a server facing an untrusted network turns things on.
///
/// ```text
///  head complete ─► strict framing ─► head_check ─► 100 Continue ─► body ─► handler
///                      (refuse)         (refuse)
/// ```
#[derive(Clone, Default)]
pub struct HttpPolicy {
    /// Refuse any request that another HTTP implementation (a proxy in front)
    /// might delimit differently: the root of request smuggling. Only
    /// HTTP/1.0 and 1.1; CRLF line ends and no control bytes; header names
    /// that are tokens joined to their colon; no `Transfer-Encoding`; at most
    /// one `Content-Length`, of digits only; at most one `Host`, and exactly
    /// one in HTTP/1.1.
    pub strict_framing: bool,
    /// Runs once per request, as soon as the head is in, so that a request
    /// that will be refused is refused before its body is sent.
    pub head_check: Option<HeadCheck>,
    /// Replaces the built-in plain-text replies for refused requests.
    pub error_response: Option<ErrorResponder>,
    /// Answer `Expect: 100-continue` once the head is accepted.
    pub expect_continue: bool,
    /// Close after the first response; later bytes are ignored.
    pub one_request_per_connection: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub connection: TcpConnectionInfo,
    pub head: RequestHead,
    pub body: Vec<u8>,
}

impl HttpRequest {
    pub fn method(&self) -> &str {
        &self.head.method
    }

    pub fn target(&self) -> &str {
        &self.head.target
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.head.header(name)
    }

    pub fn wants_connection_close(&self) -> bool {
        self.header("Connection")
            .map(|value| {
                value
                    .split(',')
                    .any(|part| part.trim().eq_ignore_ascii_case("close"))
            })
            .unwrap_or(false)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub reason: String,
    pub headers: Vec<Header>,
    pub body: Vec<u8>,
    pub close: bool,
}

impl HttpResponse {
    pub fn new(status: u16, body: impl AsRef<[u8]>) -> Self {
        Self {
            status,
            reason: default_reason(status).to_string(),
            headers: Vec::new(),
            body: body.as_ref().to_vec(),
            close: false,
        }
    }

    pub fn ok(body: impl AsRef<[u8]>) -> Self {
        Self::new(200, body)
    }

    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push(Header {
            name: name.into(),
            value: value.into(),
        });
        self
    }

    pub fn close(mut self) -> Self {
        self.close = true;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpServerError {
    Parse(Http1ParseError),
    RequestHeadTooLarge,
    RequestBodyTooLarge,
    UnsupportedChunkedRequestBody,
    UnsupportedUntilEofRequestBody,
    // The rest arise only with `HttpPolicy::strict_framing`.
    AmbiguousHead,
    UnsupportedVersion,
    TransferEncodingRefused,
    RepeatedContentLength,
    BadContentLength,
    RepeatedHost,
    MissingHost,
}

impl fmt::Display for HttpServerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(error) => write!(f, "{error}"),
            Self::RequestHeadTooLarge => f.write_str("HTTP request head is too large"),
            Self::RequestBodyTooLarge => f.write_str("HTTP request body is too large"),
            Self::UnsupportedChunkedRequestBody => {
                f.write_str("chunked HTTP request bodies are not supported yet")
            }
            Self::UnsupportedUntilEofRequestBody => {
                f.write_str("EOF-delimited HTTP request bodies are not supported")
            }
            Self::AmbiguousHead => f.write_str("malformed request"),
            Self::UnsupportedVersion => f.write_str("only HTTP/1.0 and HTTP/1.1"),
            Self::TransferEncodingRefused => f.write_str("transfer-encoding is not supported"),
            Self::RepeatedContentLength => f.write_str("repeated content-length"),
            Self::BadContentLength => f.write_str("bad content-length"),
            Self::RepeatedHost => f.write_str("repeated host"),
            Self::MissingHost => f.write_str("HTTP/1.1 needs a Host header"),
        }
    }
}

impl std::error::Error for HttpServerError {}

impl From<Http1ParseError> for HttpServerError {
    fn from(value: Http1ParseError) -> Self {
        Self::Parse(value)
    }
}

pub type HttpHandler = Arc<dyn Fn(HttpRequest) -> HttpResponse + Send + Sync + 'static>;

#[derive(Clone)]
pub struct HttpConnectionState {
    buffer: Vec<u8>,
    /// How far into `buffer` the end of the head has been looked for.
    scan: HeadScan,
    limits: HttpServerLimits,
    policy: HttpPolicy,
    /// The head of the request now arriving, once it has passed the policy.
    /// It is kept so that a body arriving a byte at a time does not have the
    /// head read and judged again for every byte.
    accepted: Option<ParsedRequestHead>,
    /// The connection is being closed: ignore anything else.
    closing: bool,
}

impl fmt::Debug for HttpConnectionState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpConnectionState")
            .field("buffered", &self.buffer.len())
            .field("limits", &self.limits)
            .finish()
    }
}

/// Where the search for the blank line that ends a head has got to.
///
/// ```text
///   \r\n            blank lines before the request line are skipped
///   GET / ...\r\n
///   Name: value\r\n
///   \r\n            the first blank line after a line ends the head
/// ```
///
/// Each byte is looked at once, however many pieces the head arrives in, so a
/// head sent a byte at a time costs no more than one sent whole.
#[derive(Debug, Clone, Copy, Default)]
struct HeadScan {
    scanned: usize,
    line_start: usize,
    /// A line that is not blank has been seen.
    in_head: bool,
}

impl HeadScan {
    /// Whether `buffer`, which only ever grows between calls, holds a whole
    /// head.
    fn complete(&mut self, buffer: &[u8]) -> bool {
        while let Some(at) = buffer[self.scanned..].iter().position(|&b| b == b'\n') {
            let end = self.scanned + at;
            let blank = matches!(&buffer[self.line_start..end], [] | [b'\r']);
            self.scanned = end + 1;
            self.line_start = end + 1;
            if !blank {
                self.in_head = true;
            } else if self.in_head {
                return true;
            }
        }
        self.scanned = buffer.len();
        false
    }
}

/// What the buffered bytes amount to.
enum Popped {
    Request(HttpRequest),
    /// The policy refused the head.
    Refused(HttpResponse),
    /// More bytes are needed; `send` goes to the client meanwhile.
    Wait {
        send: &'static [u8],
    },
}

#[derive(Debug, Clone, Copy)]
struct HttpServerLimits {
    max_request_head_bytes: usize,
    max_request_body_bytes: usize,
}

impl HttpConnectionState {
    pub fn new(options: &HttpServerOptions) -> Self {
        Self::with_policy(options, HttpPolicy::default())
    }

    pub fn with_policy(options: &HttpServerOptions, policy: HttpPolicy) -> Self {
        Self {
            policy,
            accepted: None,
            closing: false,
            buffer: Vec::new(),
            scan: HeadScan::default(),
            limits: HttpServerLimits {
                max_request_head_bytes: options.max_request_head_bytes.max(1),
                max_request_body_bytes: options.max_request_body_bytes,
            },
        }
    }

    pub fn receive(
        &mut self,
        connection: TcpConnectionInfo,
        bytes: &[u8],
        handler: &HttpHandler,
    ) -> TcpHandlerResult {
        if self.closing {
            return TcpHandlerResult::default();
        }
        self.buffer.extend_from_slice(bytes);
        let mut output = Vec::new();

        while !self.closing {
            match self.pop_request(connection) {
                Ok(Popped::Request(request)) => {
                    let request_close =
                        request.wants_connection_close() || self.policy.one_request_per_connection;
                    let mut response = handler(request);
                    response.close = response.close || request_close;
                    self.closing = response.close;
                    output.extend(serialize_response(&response));
                }
                Ok(Popped::Refused(mut response)) => {
                    response.close = true;
                    self.closing = true;
                    output.extend(serialize_response(&response));
                }
                Ok(Popped::Wait { send }) => {
                    output.extend_from_slice(send);
                    break;
                }
                Err(error) => {
                    let mut response = match &self.policy.error_response {
                        Some(respond) => respond(&error),
                        None => error_response(error),
                    };
                    response.close = true;
                    self.closing = true;
                    output.extend(serialize_response(&response));
                }
            }
        }

        if self.closing {
            self.buffer = Vec::new();
            TcpHandlerResult::write_and_close(output)
        } else if output.is_empty() {
            TcpHandlerResult::default()
        } else {
            TcpHandlerResult::write(output)
        }
    }

    fn pop_request(&mut self, connection: TcpConnectionInfo) -> Result<Popped, HttpServerError> {
        let mut send: &'static [u8] = b"";
        let parsed = match self.accepted.take() {
            Some(parsed) => parsed,
            None => {
                // Strict framing has no use for blank lines before a request.
                if self.policy.strict_framing && matches!(self.buffer.first(), Some(b'\r' | b'\n'))
                {
                    return Err(HttpServerError::AmbiguousHead);
                }
                if !self.scan.complete(&self.buffer) {
                    // Whatever the unfinished head holds, it may not pass the
                    // limit: blank lines count too.
                    if self.buffer.len() > self.limits.max_request_head_bytes {
                        return Err(HttpServerError::RequestHeadTooLarge);
                    }
                    return Ok(Popped::Wait { send: b"" });
                }
                // The next head is looked for from the start of what is left.
                self.scan = HeadScan::default();
                let parsed = parse_request_head(&self.buffer)?;

                if parsed.body_offset > self.limits.max_request_head_bytes {
                    return Err(HttpServerError::RequestHeadTooLarge);
                }
                if self.policy.strict_framing {
                    check_framing(&self.buffer[..parsed.body_offset], &parsed.head)?;
                }

                let body_len = body_length(&parsed.body_kind)?;
                if body_len > self.limits.max_request_body_bytes {
                    return Err(HttpServerError::RequestBodyTooLarge);
                }
                if self.policy.strict_framing {
                    check_host(&parsed.head)?;
                }

                if let Some(check) = &self.policy.head_check {
                    if let Some(refusal) = check(&connection, &parsed.head) {
                        return Ok(Popped::Refused(refusal));
                    }
                }
                let expects = parsed
                    .head
                    .header("Expect")
                    .is_some_and(|value| value.eq_ignore_ascii_case("100-continue"));
                let version = (parsed.head.version.major, parsed.head.version.minor);
                if self.policy.expect_continue && expects && version == (1, 1) && body_len > 0 {
                    send = b"HTTP/1.1 100 Continue\r\n\r\n";
                }
                parsed
            }
        };

        let required = parsed.body_offset + body_length(&parsed.body_kind)?;
        if self.buffer.len() < required {
            self.accepted = Some(parsed);
            return Ok(Popped::Wait { send });
        }

        // A whole request: a 100 Continue would now be pointless but harmless,
        // and it is dropped here by not being returned.
        let body = self.buffer[parsed.body_offset..required].to_vec();
        self.buffer.drain(..required);
        Ok(Popped::Request(HttpRequest {
            connection,
            head: parsed.head,
            body,
        }))
    }
}

fn body_length(kind: &BodyKind) -> Result<usize, HttpServerError> {
    match kind {
        BodyKind::None => Ok(0),
        BodyKind::ContentLength(length) => Ok(*length),
        BodyKind::Chunked => Err(HttpServerError::UnsupportedChunkedRequestBody),
        BodyKind::UntilEof => Err(HttpServerError::UnsupportedUntilEofRequestBody),
    }
}

/// The checks behind [`HttpPolicy::strict_framing`]. `head` is the raw bytes
/// up to and including the blank line.
fn check_framing(head: &[u8], parsed: &RequestHead) -> Result<(), HttpServerError> {
    if !is_unambiguous(head) {
        return Err(HttpServerError::AmbiguousHead);
    }
    // As written: the parser also reads `HTTP/01.+1` as 1.1.
    let line = head.split(|&b| b == b'\r').next().unwrap_or_default();
    if !line.ends_with(b" HTTP/1.0") && !line.ends_with(b" HTTP/1.1") {
        return Err(HttpServerError::UnsupportedVersion);
    }
    let values = |name: &'static str| {
        parsed
            .headers
            .iter()
            .filter(move |header| header.name.eq_ignore_ascii_case(name))
            .map(|header| header.value.as_str())
    };
    if values("Transfer-Encoding").next().is_some() {
        return Err(HttpServerError::TransferEncodingRefused);
    }
    if values("Content-Length").count() > 1 {
        return Err(HttpServerError::RepeatedContentLength);
    }
    // `+5` is a number to Rust, not to HTTP.
    if values("Content-Length").any(|v| v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit())) {
        return Err(HttpServerError::BadContentLength);
    }
    Ok(())
}

/// The `Host` half of strict framing. It runs after the body length is
/// judged, so that an oversized request is called oversized.
fn check_host(parsed: &RequestHead) -> Result<(), HttpServerError> {
    let hosts = parsed
        .headers
        .iter()
        .filter(|header| header.name.eq_ignore_ascii_case("Host"))
        .count();
    match hosts {
        1 => Ok(()),
        0 if (parsed.version.major, parsed.version.minor) == (1, 0) => Ok(()),
        0 => Err(HttpServerError::MissingHost),
        _ => Err(HttpServerError::RepeatedHost),
    }
}

/// Is this a head that every HTTP implementation reads the same way? CRLF line
/// ends only; a request line of three parts and two spaces; header names that
/// are tokens, joined to their colon (so no folded lines); no control bytes.
fn is_unambiguous(head: &[u8]) -> bool {
    let Some(body) = head.strip_suffix(b"\r\n\r\n") else {
        return false;
    };
    let mut lines = Vec::new();
    let mut rest = body;
    while let Some(i) = rest.windows(2).position(|w| w == b"\r\n") {
        lines.push(&rest[..i]);
        rest = &rest[i + 2..];
    }
    lines.push(rest);
    let clean = |line: &&[u8]| line.iter().all(|&b| b == b'\t' || (b >= 0x20 && b != 0x7f));
    let request_line = lines.first().is_some_and(|line| {
        let parts: Vec<&[u8]> = line.split(|&b| b == b' ').collect();
        parts.len() == 3
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.iter().all(u8::is_ascii_graphic))
    });
    request_line
        && lines.iter().all(clean)
        && lines.iter().skip(1).all(|line| {
            line.iter()
                .position(|&b| b == b':')
                .is_some_and(|i| i > 0 && line[..i].iter().all(is_token_byte))
        })
}

pub struct HttpServer<P> {
    runtime: TcpRuntime<P, HttpConnectionState>,
}

impl<P> HttpServer<P>
where
    P: transport_platform::TransportPlatform,
{
    pub fn local_addr(&self) -> SocketAddr {
        self.runtime.local_addr()
    }

    pub fn stop_handle(&self) -> tcp_runtime::StopHandle {
        self.runtime.stop_handle()
    }

    /// Deadlines, per-peer cap and refusal replies for new connections.
    pub fn set_connection_policy(&mut self, policy: ConnectionPolicy) {
        self.runtime.set_connection_policy(policy);
    }

    pub fn serve(&mut self) -> Result<(), PlatformError> {
        self.runtime.serve()
    }
}

impl<P> HttpServer<P>
where
    P: transport_platform::TransportPlatform,
{
    pub fn bind<F>(
        platform: P,
        address: tcp_runtime::BindAddress,
        options: HttpServerOptions,
        handler: F,
    ) -> Result<Self, PlatformError>
    where
        F: Fn(HttpRequest) -> HttpResponse + Send + Sync + 'static,
    {
        Self::bind_with_policy(platform, address, options, HttpPolicy::default(), handler)
    }

    pub fn bind_with_policy<F>(
        platform: P,
        address: tcp_runtime::BindAddress,
        options: HttpServerOptions,
        policy: HttpPolicy,
        handler: F,
    ) -> Result<Self, PlatformError>
    where
        F: Fn(HttpRequest) -> HttpResponse + Send + Sync + 'static,
    {
        let handler: HttpHandler = Arc::new(handler);
        let state_options = options.clone();
        let runtime = TcpRuntime::bind_with_state(
            platform,
            address,
            options.tcp,
            move |_| HttpConnectionState::with_policy(&state_options, policy.clone()),
            move |info, state, bytes| state.receive(info, bytes, &handler),
            |_, _| {},
        )?;
        Ok(Self { runtime })
    }
}

#[cfg(any(
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
impl HttpServer<transport_platform::bsd::KqueueTransportPlatform> {
    pub fn bind_kqueue<A, F>(
        addr: A,
        options: HttpServerOptions,
        handler: F,
    ) -> Result<Self, PlatformError>
    where
        A: ToSocketAddrs,
        F: Fn(HttpRequest) -> HttpResponse + Send + Sync + 'static,
    {
        let address = resolve_first_socket_addr(addr)?;
        let platform = transport_platform::bsd::KqueueTransportPlatform::new()?;
        Self::bind(
            platform,
            tcp_runtime::BindAddress::Ip(address),
            options,
            handler,
        )
    }
}

#[cfg(target_os = "linux")]
impl HttpServer<transport_platform::linux::EpollTransportPlatform> {
    pub fn bind_epoll<A, F>(
        addr: A,
        options: HttpServerOptions,
        handler: F,
    ) -> Result<Self, PlatformError>
    where
        A: ToSocketAddrs,
        F: Fn(HttpRequest) -> HttpResponse + Send + Sync + 'static,
    {
        let address = resolve_first_socket_addr(addr)?;
        let platform = transport_platform::linux::EpollTransportPlatform::new()?;
        Self::bind(
            platform,
            tcp_runtime::BindAddress::Ip(address),
            options,
            handler,
        )
    }
}

#[cfg(target_os = "windows")]
impl HttpServer<transport_platform::windows::WindowsTransportPlatform> {
    pub fn bind_windows<A, F>(
        addr: A,
        options: HttpServerOptions,
        handler: F,
    ) -> Result<Self, PlatformError>
    where
        A: ToSocketAddrs,
        F: Fn(HttpRequest) -> HttpResponse + Send + Sync + 'static,
    {
        let address = resolve_first_socket_addr(addr)?;
        let platform = transport_platform::windows::WindowsTransportPlatform::new()?;
        Self::bind(
            platform,
            tcp_runtime::BindAddress::Ip(address),
            options,
            handler,
        )
    }
}

/// A parallel HTTP/1 server: the **sharded** counterpart of [`HttpServer`]
/// (LANG-FULL / WEB01a-1).
///
/// `HttpServer` drives every connection on a single reactor thread, so handlers
/// never overlap — one slow request stalls all others. `ShardedHttpServer` runs
/// the **same** per-connection [`HttpConnectionState`] machine across
/// `worker_count` reactor threads (a [`ShardedTcpRuntime`]). Connections are
/// distributed across the shards (with an explicit accept fan-out on macOS/BSD,
/// since `SO_REUSEPORT` does not load-balance accepts there), so requests on
/// *different* connections handled by different shards run **concurrently**.
///
/// The request handler contract is unchanged: it is still a synchronous
/// `Fn(HttpRequest) -> HttpResponse` invoked inline on the owning shard, so the
/// response is produced and written on the same thread and HTTP/1.1 response
/// ordering on a single connection is preserved automatically. The handler is
/// shared (`Arc`) across all shards and must therefore be `Send + Sync`.
///
/// Two pipelined requests on the *same* connection still serialise — that is
/// correct for HTTP/1.1 (responses must be written in request order). Parallelism
/// is across connections, bounded by `worker_count`.
pub struct ShardedHttpServer<P> {
    runtime: ShardedTcpRuntime<P, HttpConnectionState>,
}

impl<P> ShardedHttpServer<P> {
    /// The local socket address the server is bound to.
    pub fn local_addr(&self) -> SocketAddr {
        self.runtime.local_addr()
    }

    /// The number of reactor shards (handler-parallelism degree).
    pub fn worker_count(&self) -> usize {
        self.runtime.worker_count()
    }

    /// A handle that can stop every shard from another thread.
    pub fn stop_handle(&self) -> ShardedStopHandle {
        self.runtime.stop_handle()
    }
}

impl<P> ShardedHttpServer<P>
where
    P: transport_platform::TransportPlatform + Send + 'static,
{
    /// Run all shard reactors until stopped. Blocks the calling thread.
    pub fn serve(&mut self) -> Result<(), PlatformError> {
        self.runtime.serve()
    }
}

/// Build the `(init, receive)` closures shared by every platform's sharded bind.
/// The `on_close` is a no-op (mirrors [`HttpServer::bind`]). Factored out so the
/// per-platform constructors below stay one line of real logic each.
///
/// Returns the handler wrapped in an `Arc` plus a clone of the options for the
/// per-connection state factory — both captured by the returned closures.
macro_rules! sharded_http_closures {
    ($handler:expr, $options:expr) => {{
        let handler: HttpHandler = Arc::new($handler);
        let state_options = $options.clone();
        (
            move |_info: TcpConnectionInfo| HttpConnectionState::new(&state_options),
            move |info: TcpConnectionInfo, state: &mut HttpConnectionState, bytes: &[u8]| {
                state.receive(info, bytes, &handler)
            },
        )
    }};
}

#[cfg(any(
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
impl ShardedHttpServer<transport_platform::bsd::KqueueTransportPlatform> {
    /// Bind a kqueue-backed sharded server (macOS / BSD) with `worker_count`
    /// reactor shards.
    pub fn bind_kqueue_sharded<A, F>(
        addr: A,
        options: HttpServerOptions,
        worker_count: usize,
        handler: F,
    ) -> Result<Self, PlatformError>
    where
        A: ToSocketAddrs,
        F: Fn(HttpRequest) -> HttpResponse + Send + Sync + 'static,
    {
        let (init, receive) = sharded_http_closures!(handler, options);
        let runtime = TcpRuntime::bind_kqueue_sharded_with_state(
            addr,
            options.tcp,
            worker_count,
            init,
            receive,
            |_, _| {},
        )?;
        Ok(Self { runtime })
    }
}

#[cfg(target_os = "linux")]
impl ShardedHttpServer<transport_platform::linux::EpollTransportPlatform> {
    /// Bind an epoll-backed sharded server (Linux) with `worker_count` reactor
    /// shards.
    pub fn bind_epoll_sharded<A, F>(
        addr: A,
        options: HttpServerOptions,
        worker_count: usize,
        handler: F,
    ) -> Result<Self, PlatformError>
    where
        A: ToSocketAddrs,
        F: Fn(HttpRequest) -> HttpResponse + Send + Sync + 'static,
    {
        let (init, receive) = sharded_http_closures!(handler, options);
        let runtime = TcpRuntime::bind_epoll_sharded_with_state(
            addr,
            options.tcp,
            worker_count,
            init,
            receive,
            |_, _| {},
        )?;
        Ok(Self { runtime })
    }
}

#[cfg(target_os = "windows")]
impl ShardedHttpServer<transport_platform::windows::WindowsTransportPlatform> {
    /// Bind an IOCP-backed sharded server (Windows) with `worker_count` reactor
    /// shards.
    pub fn bind_windows_sharded<A, F>(
        addr: A,
        options: HttpServerOptions,
        worker_count: usize,
        handler: F,
    ) -> Result<Self, PlatformError>
    where
        A: ToSocketAddrs,
        F: Fn(HttpRequest) -> HttpResponse + Send + Sync + 'static,
    {
        let (init, receive) = sharded_http_closures!(handler, options);
        let runtime = TcpRuntime::bind_windows_sharded_with_state(
            addr,
            options.tcp,
            worker_count,
            init,
            receive,
            |_, _| {},
        )?;
        Ok(Self { runtime })
    }
}

/// A **deferred-response / mailbox** HTTP server (WEB01b-1a): per-request
/// parallelism via an in-process worker pool.
///
/// `HttpServer` runs one reactor with an inline handler; `ShardedHttpServer`
/// runs N reactors with inline handlers (parallel *by connection*).
/// `MailboxHttpServer` runs a single reactor that, on framing a complete
/// request, **submits it as a job** to a `worker_count`-thread pool and returns
/// immediately; a worker runs the handler and a response-router thread writes the
/// serialized response back to the originating connection. Handler concurrency is
/// thereby decoupled from the I/O thread — parallel *by request*.
///
/// Each framed request is submitted to the pool as it arrives, so a single
/// connection can have many requests in flight at once (full HTTP/1.1
/// pipelining). **WEB01b-1b** keeps the wire correct: the server enables the
/// mailbox's `ordered_responses`, so the response router writes each connection's
/// replies in **submission order** (a per-connection reorder buffer) even though
/// the worker pool finishes them out of order. The reorder buffer is bounded by
/// the pool's queue depth — a connection that pipelines past it is shed with a
/// 503 (backpressure), never unbounded buffering. (We intentionally do not use
/// `stream-reactor`'s `defer_read` for gating: it replays the deferred chunk on
/// resume, which would corrupt framing for bytes the handler already consumed —
/// see the handler comment in `bind`.) Parallelism is across requests, bounded by
/// `worker_count`. The platform (kqueue / epoll / IOCP) is selected internally by
/// `EmbeddableTcpServer`, so this type is cross-platform with no per-OS binds.
#[derive(Clone)]
pub struct MailboxHttpServer {
    inner: EmbeddableTcpServer<HttpConnectionState>,
}

impl MailboxHttpServer {
    /// Bind `host:port` with a `worker_count`-thread handler pool.
    pub fn bind<F>(
        host: &str,
        port: u16,
        options: HttpServerOptions,
        worker_count: usize,
        handler: F,
    ) -> std::io::Result<Self>
    where
        F: Fn(HttpRequest) -> HttpResponse + Send + Sync + 'static,
    {
        let handler = Arc::new(handler);
        let state_options = options.clone();
        let inner = EmbeddableTcpServer::new_inprocess_mailbox(
            EmbeddableTcpServerOptions {
                host: host.to_string(),
                port,
                worker_processes: worker_count.max(1),
                // WEB01b-1b: write each connection's responses back in submission
                // order so a pipelined keep-alive connection's replies stay in
                // HTTP/1.1 request order even when the pool finishes them out of
                // order (the pool is unordered). The reorder buffer is bounded by
                // the pool's queue depth — a connection that pipelines past it gets
                // a 503 (backpressure), not unbounded buffering.
                ordered_responses: true,
                ..EmbeddableTcpServerOptions::default()
            },
            // init — one HTTP connection state (buffer + limits) per connection.
            move |_info: TcpConnectionInfo| HttpConnectionState::new(&state_options),
            // handler — frame each complete request as it arrives and submit it as
            // a job to the pool. The worker runs the handler off the reactor thread
            // and the response router writes the reply back.
            //
            // Once the buffer holds no further complete request we return
            // `default()` (keep reading) — deliberately NOT `defer_read()`. In
            // `stream-reactor`, `defer_read` does not mean "pause output"; it means
            // "I did NOT consume these bytes — replay this chunk when reads resume."
            // Since we DID consume the bytes here (drained the buffer and submitted
            // the jobs), returning `defer_read` would have the reactor replay the
            // already-consumed chunk on the next `resume_all_reads()` (which fires
            // for ANY connection's response), re-feeding a possibly TCP-fragmented
            // tail into the buffer — corrupting framing (a duplicate submit, or a
            // malformed-head 400 emitted before the real response). So we keep
            // reading instead. Pipelined requests on one connection are all
            // submitted; the mailbox's `ordered_responses` (enabled below) writes
            // their replies back in submission order via a per-connection reorder
            // buffer (WEB01b-1b), so the wire stays HTTP/1.1-correct.
            |info: TcpConnectionInfo, state: &mut HttpConnectionState, bytes: &[u8], submitter| {
                // A refused connection is closing: keep nothing more of it.
                if state.closing {
                    return TcpHandlerResult::default();
                }
                state.buffer.extend_from_slice(bytes);
                // Drain EVERY complete request the read delivered — a single TCP
                // read can carry more than one (coalesced segments, or a pipelined
                // client). Calling `pop_request` only once would strand the extras
                // in the buffer until the next read, hanging a client that sent them
                // together and then waited. Each iteration submits one framed
                // request; `pop_request` returns `Ok(None)` when only a partial
                // request remains (keep reading) and `Err` on a malformed/oversize
                // one (close with an error response).
                loop {
                    match state.pop_request(info) {
                        Ok(Popped::Request(request)) => match submitter.submit(info.id, request) {
                            // Keep draining any further buffered requests.
                            Ok(_) => continue,
                            // Pool queue full → shed load with 503 (backpressure),
                            // rather than buffering unboundedly.
                            Err(_) => {
                                return TcpHandlerResult::write_and_close(serialize_response(
                                    &HttpResponse::new(503, "Service Unavailable")
                                        .with_header("Content-Type", "text/plain")
                                        .close(),
                                ))
                            }
                        },
                        // This server has the default policy, which neither
                        // refuses a head nor sends anything while waiting.
                        Ok(Popped::Refused(response)) => {
                            return TcpHandlerResult::write_and_close(serialize_response(&response))
                        }
                        Ok(Popped::Wait { .. }) => return TcpHandlerResult::default(),
                        Err(error) => {
                            state.closing = true;
                            state.buffer = Vec::new();
                            return TcpHandlerResult::write_and_close(serialize_response(
                                &error_response(error),
                            ));
                        }
                    }
                }
            },
            // on_close — nothing connection-specific to release.
            |_info, _state| {},
            // map_response — serialize the worker's response back to the connection.
            |response: HttpResponse| {
                let close = response.close;
                let bytes = serialize_response(&response);
                Ok(if close {
                    TcpMailboxFrame::write_and_close(bytes)
                } else {
                    TcpMailboxFrame::write(bytes)
                })
            },
            // worker_fn — run the user handler on a pool thread; honor Connection: close.
            move |job: JobRequest<HttpRequest>| {
                let request = job.payload;
                let wants_close = request.wants_connection_close();
                let mut response = handler(request);
                response.close = response.close || wants_close;
                JobResult::Ok { payload: response }
            },
        )?;
        Ok(Self { inner })
    }

    /// The local socket address the server is bound to.
    pub fn local_addr(&self) -> SocketAddr {
        self.inner.local_addr()
    }

    /// Whether the server is currently serving.
    pub fn is_running(&self) -> bool {
        self.inner.is_running()
    }

    /// Signal the server to stop.
    pub fn stop(&self) {
        self.inner.stop();
    }

    /// Run the event loop until stopped. Blocks the calling thread.
    pub fn serve(&self) -> std::io::Result<()> {
        self.inner.serve()
    }
}

/// The bytes of a response, for replies sent below the request handler (see
/// [`ConnectionPolicy`]).
///
/// A response that would break the framing (a header name that is not a token,
/// or a CR, LF or NUL in a value or the reason) is replaced, whole, by a bare
/// 500: header values often come from a request, a redirect target for one.
pub fn serialize_response(response: &HttpResponse) -> Vec<u8> {
    if !stays_in_its_lines(response) {
        let close = if response.close {
            "Connection: close\r\n"
        } else {
            ""
        };
        return format!("HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n{close}\r\n")
            .into_bytes();
    }
    let mut output = Vec::new();
    let reason = if response.reason.is_empty() {
        default_reason(response.status)
    } else {
        &response.reason
    };
    output.extend_from_slice(format!("HTTP/1.1 {} {}\r\n", response.status, reason).as_bytes());

    let has_content_length = response
        .headers
        .iter()
        .any(|header| header.name.eq_ignore_ascii_case("Content-Length"));
    let has_connection = response
        .headers
        .iter()
        .any(|header| header.name.eq_ignore_ascii_case("Connection"));

    for header in &response.headers {
        output.extend_from_slice(header.name.as_bytes());
        output.extend_from_slice(b": ");
        output.extend_from_slice(header.value.as_bytes());
        output.extend_from_slice(b"\r\n");
    }
    if !has_content_length {
        output.extend_from_slice(format!("Content-Length: {}\r\n", response.body.len()).as_bytes());
    }
    if response.close && !has_connection {
        output.extend_from_slice(b"Connection: close\r\n");
    }

    output.extend_from_slice(b"\r\n");
    output.extend_from_slice(&response.body);
    output
}

/// Whether a byte may be part of a token (RFC 9110 section 5.6.2), which a
/// header name is.
fn is_token_byte(b: &u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(b)
}

/// Whether everything written into the head stays where it was put.
fn stays_in_its_lines(response: &HttpResponse) -> bool {
    let one_line = |text: &str| !text.bytes().any(|b| matches!(b, b'\r' | b'\n' | 0));
    one_line(&response.reason)
        && response.headers.iter().all(|header| {
            !header.name.is_empty()
                && header.name.as_bytes().iter().all(is_token_byte)
                && one_line(&header.value)
        })
}

fn error_response(error: HttpServerError) -> HttpResponse {
    let (status, message) = match error {
        HttpServerError::RequestHeadTooLarge | HttpServerError::RequestBodyTooLarge => {
            (413, "Payload Too Large")
        }
        HttpServerError::UnsupportedChunkedRequestBody
        | HttpServerError::UnsupportedUntilEofRequestBody => (501, "Not Implemented"),
        HttpServerError::UnsupportedVersion => (505, "HTTP Version Not Supported"),
        _ => (400, "Bad Request"),
    };
    HttpResponse::new(status, message.as_bytes())
        .with_header("Content-Type", "text/plain")
        .close()
}

fn default_reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        422 => "Unprocessable Entity",
        426 => "Upgrade Required",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        505 => "HTTP Version Not Supported",
        _ => "OK",
    }
}

fn resolve_first_socket_addr<A: ToSocketAddrs>(addr: A) -> Result<SocketAddr, PlatformError> {
    addr.to_socket_addrs()
        .map_err(PlatformError::from)?
        .next()
        .ok_or_else(|| PlatformError::Io("no socket addresses resolved".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{self, Read, Write};
    use std::net::{Shutdown, TcpStream};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier};
    use std::thread;
    use std::time::Duration;

    const DEFAULT_STRESS_CLIENTS: usize = 128;
    const DEFAULT_STRESS_REQUESTS_PER_CLIENT: usize = 4;

    fn connection() -> TcpConnectionInfo {
        TcpConnectionInfo {
            id: tcp_runtime::ConnectionId(7),
            peer_addr: SocketAddr::from(([127, 0, 0, 1], 43_210)),
            local_addr: SocketAddr::from(([127, 0, 0, 1], 80)),
        }
    }

    #[test]
    fn serializes_simple_http_response() {
        let response = HttpResponse::ok("hello").with_header("Content-Type", "text/plain");
        let bytes = serialize_response(&response);
        let text = String::from_utf8(bytes).expect("response utf8");
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(text.contains("Content-Length: 5\r\n"));
        assert!(text.ends_with("\r\n\r\nhello"));
    }

    #[test]
    fn a_response_that_would_break_the_framing_is_not_sent() {
        let bad = [
            HttpResponse::ok("secret").with_header("X-A", "a\r\nX-B: b"),
            HttpResponse::ok("secret").with_header("X-A", "a\nX-B: b"),
            HttpResponse::ok("secret").with_header("X-A", "a\0"),
            HttpResponse::ok("secret").with_header("X A", "a"),
            HttpResponse::ok("secret").with_header("X-A:", "a"),
            HttpResponse::ok("secret").with_header("", "a"),
            HttpResponse::ok("secret").with_header("X-A\r\nX-B", "a"),
            HttpResponse {
                reason: "OK\r\nX-B: b".into(),
                ..HttpResponse::new(200, "secret")
            },
        ];
        for response in bad {
            let text = String::from_utf8(serialize_response(&response)).expect("utf8");
            assert_eq!(
                text,
                "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n"
            );
        }
        let closing = HttpResponse::ok("secret").with_header("X-A", "\r").close();
        assert!(serialize_response(&closing).ends_with(b"Connection: close\r\n\r\n"));
        let fine = HttpResponse::ok("").with_header("X-Tab.ok!", "a\tb caf\u{e9}");
        assert!(serialize_response(&fine).starts_with(b"HTTP/1.1 200 OK\r\n"));
    }

    #[test]
    fn buffers_fragmented_request_until_complete() {
        let mut state = HttpConnectionState::new(&HttpServerOptions::default());
        let handler: HttpHandler = Arc::new(|request| {
            assert_eq!(request.method(), "POST");
            assert_eq!(request.target(), "/submit");
            assert_eq!(request.body, b"hello");
            HttpResponse::ok("done")
        });

        let first = state.receive(
            connection(),
            b"POST /submit HTTP/1.1\r\nHost: example.com\r\nContent-Length: 5\r\n\r\nhe",
            &handler,
        );
        assert!(first.write.is_empty());
        assert!(!first.close);

        let second = state.receive(connection(), b"llo", &handler);
        let text = String::from_utf8(second.write).expect("response utf8");
        assert!(text.contains("Content-Length: 4\r\n"));
        assert!(text.ends_with("\r\n\r\ndone"));
    }

    #[test]
    fn handles_pipelined_requests_in_one_tcp_read() {
        let mut state = HttpConnectionState::new(&HttpServerOptions::default());
        let handler: HttpHandler =
            Arc::new(|request| HttpResponse::ok(format!("seen {}", request.target())));

        let result = state.receive(
            connection(),
            b"GET /one HTTP/1.1\r\n\r\nGET /two HTTP/1.1\r\n\r\n",
            &handler,
        );
        let text = String::from_utf8(result.write).expect("response utf8");
        assert!(text.contains("seen /one"));
        assert!(text.contains("seen /two"));
        assert!(!result.close);
    }

    #[test]
    fn parse_errors_close_connection_with_bad_request() {
        let mut state = HttpConnectionState::new(&HttpServerOptions::default());
        let handler: HttpHandler = Arc::new(|_| HttpResponse::ok("never"));

        let result = state.receive(connection(), b"bad\r\n\r\n", &handler);
        let text = String::from_utf8(result.write).expect("response utf8");
        assert!(text.starts_with("HTTP/1.1 400 Bad Request\r\n"));
        assert!(result.close);
    }

    #[test]
    fn chunked_requests_are_rejected_until_supported() {
        let mut state = HttpConnectionState::new(&HttpServerOptions::default());
        let handler: HttpHandler = Arc::new(|_| HttpResponse::ok("never"));

        let result = state.receive(
            connection(),
            b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
            &handler,
        );
        let text = String::from_utf8(result.write).expect("response utf8");
        assert!(text.starts_with("HTTP/1.1 501 Not Implemented\r\n"));
        assert!(result.close);
    }

    #[test]
    #[ignore]
    fn native_http_server_handles_pipelined_requests_under_concurrent_load() {
        let client_count = stress_count("EMBEDDABLE_HTTP_STRESS_CLIENTS", DEFAULT_STRESS_CLIENTS);
        let requests_per_client = stress_count(
            "EMBEDDABLE_HTTP_STRESS_REQUESTS_PER_CLIENT",
            DEFAULT_STRESS_REQUESTS_PER_CLIENT,
        );
        let expected_requests = client_count.saturating_mul(requests_per_client);
        let seen_requests = Arc::new(AtomicUsize::new(0));
        let handler_seen = Arc::clone(&seen_requests);
        let options = HttpServerOptions {
            tcp: TcpRuntimeOptions {
                max_connections: client_count.saturating_add(64),
                read_buffer_size: 2048,
                poll_timeout: Duration::from_millis(1),
                ..TcpRuntimeOptions::default()
            },
            ..HttpServerOptions::default()
        };
        let mut server = bind_native_http_server(("127.0.0.1", 0), options, move |request| {
            handler_seen.fetch_add(1, Ordering::SeqCst);
            HttpResponse::ok(format!("ok:{}:{}", request.method(), request.target()))
                .with_header("Content-Type", "text/plain")
        })
        .expect("bind native HTTP server");
        let addr = server.local_addr();
        let stop = server.stop_handle();
        let server_thread = thread::spawn(move || server.serve());
        let barrier = Arc::new(Barrier::new(client_count));

        let clients = (0..client_count)
            .map(|client_index| {
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    barrier.wait();
                    exercise_http_client(addr, client_index, requests_per_client)
                })
            })
            .collect::<Vec<_>>();

        for client in clients {
            client
                .join()
                .expect("HTTP stress client thread")
                .expect("HTTP stress client");
        }

        stop.stop();
        server_thread
            .join()
            .expect("HTTP server thread")
            .expect("HTTP server result");
        assert_eq!(seen_requests.load(Ordering::SeqCst), expected_requests);
    }

    fn stress_count(var: &str, default: usize) -> usize {
        std::env::var(var)
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(default)
    }

    fn exercise_http_client(
        addr: SocketAddr,
        client_index: usize,
        requests_per_client: usize,
    ) -> io::Result<()> {
        let mut stream = TcpStream::connect(addr)?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        stream.set_write_timeout(Some(Duration::from_secs(10)))?;

        let mut request_bytes = Vec::new();
        let mut expected_bodies = Vec::with_capacity(requests_per_client);
        for request_index in 0..requests_per_client {
            let target = format!("/stress/{client_index}/{request_index}");
            expected_bodies.push(format!("ok:GET:{target}"));
            request_bytes.extend_from_slice(
                format!(
                    "GET {target} HTTP/1.1\r\nHost: localhost\r\n{}\r\n",
                    if request_index + 1 == requests_per_client {
                        "Connection: close\r\n"
                    } else {
                        ""
                    }
                )
                .as_bytes(),
            );
        }

        stream.write_all(&request_bytes)?;
        stream.shutdown(Shutdown::Write)?;

        let mut response = Vec::new();
        stream.read_to_end(&mut response)?;
        let text = String::from_utf8(response).map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("HTTP response was not UTF-8: {error}"),
            )
        })?;
        let response_count = text.matches("HTTP/1.1 200 OK\r\n").count();
        if response_count != requests_per_client {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("expected {requests_per_client} responses, got {response_count}: {text}"),
            ));
        }
        for body in expected_bodies {
            if !text.contains(&body) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("missing response body {body}: {text}"),
                ));
            }
        }
        Ok(())
    }

    #[cfg(any(
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    fn bind_native_http_server<A, F>(
        addr: A,
        options: HttpServerOptions,
        handler: F,
    ) -> Result<HttpServer<transport_platform::bsd::KqueueTransportPlatform>, PlatformError>
    where
        A: ToSocketAddrs,
        F: Fn(HttpRequest) -> HttpResponse + Send + Sync + 'static,
    {
        HttpServer::bind_kqueue(addr, options, handler)
    }

    #[cfg(target_os = "linux")]
    fn bind_native_http_server<A, F>(
        addr: A,
        options: HttpServerOptions,
        handler: F,
    ) -> Result<HttpServer<transport_platform::linux::EpollTransportPlatform>, PlatformError>
    where
        A: ToSocketAddrs,
        F: Fn(HttpRequest) -> HttpResponse + Send + Sync + 'static,
    {
        HttpServer::bind_epoll(addr, options, handler)
    }

    #[cfg(target_os = "windows")]
    fn bind_native_http_server<A, F>(
        addr: A,
        options: HttpServerOptions,
        handler: F,
    ) -> Result<HttpServer<transport_platform::windows::WindowsTransportPlatform>, PlatformError>
    where
        A: ToSocketAddrs,
        F: Fn(HttpRequest) -> HttpResponse + Send + Sync + 'static,
    {
        HttpServer::bind_windows(addr, options, handler)
    }

    // ── WEB01a-1: sharded server bind + concurrency test ──────────────────────

    #[cfg(any(
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    fn bind_native_sharded_http_server<A, F>(
        addr: A,
        options: HttpServerOptions,
        worker_count: usize,
        handler: F,
    ) -> Result<ShardedHttpServer<transport_platform::bsd::KqueueTransportPlatform>, PlatformError>
    where
        A: ToSocketAddrs,
        F: Fn(HttpRequest) -> HttpResponse + Send + Sync + 'static,
    {
        ShardedHttpServer::bind_kqueue_sharded(addr, options, worker_count, handler)
    }

    #[cfg(target_os = "linux")]
    fn bind_native_sharded_http_server<A, F>(
        addr: A,
        options: HttpServerOptions,
        worker_count: usize,
        handler: F,
    ) -> Result<ShardedHttpServer<transport_platform::linux::EpollTransportPlatform>, PlatformError>
    where
        A: ToSocketAddrs,
        F: Fn(HttpRequest) -> HttpResponse + Send + Sync + 'static,
    {
        ShardedHttpServer::bind_epoll_sharded(addr, options, worker_count, handler)
    }

    // Windows has no load-balancing `SO_REUSEPORT`; `tcp-runtime` serves a
    // multi-worker runtime there through the same accept fan-out macOS/BSD use.
    #[cfg(target_os = "windows")]
    fn bind_native_sharded_http_server<A, F>(
        addr: A,
        options: HttpServerOptions,
        worker_count: usize,
        handler: F,
    ) -> Result<ShardedHttpServer<transport_platform::windows::WindowsTransportPlatform>, PlatformError>
    where
        A: ToSocketAddrs,
        F: Fn(HttpRequest) -> HttpResponse + Send + Sync + 'static,
    {
        ShardedHttpServer::bind_windows_sharded(addr, options, worker_count, handler)
    }

    /// A `ShardedHttpServer` with several reactor shards serves many concurrent
    /// clients correctly: every request gets its matching response and the
    /// handler is invoked exactly once per request, regardless of which shard a
    /// connection lands on. This proves the sharded wiring (WEB01a-1) preserves
    /// the single-server request/response contract under cross-connection
    /// parallelism. (Throughput *scaling* is measured separately on a CPU-bound
    /// benchmark — see WEB01a-2; an echo handler is latency-bound and would not
    /// show speedup here.)
    #[test]
    fn sharded_http_server_serves_concurrent_clients_across_shards() {
        let worker_count = 4;
        let client_count = 16;
        let requests_per_client = 4;
        let seen_requests = Arc::new(AtomicUsize::new(0));
        let handler_seen = Arc::clone(&seen_requests);

        let mut server = bind_native_sharded_http_server(
            ("127.0.0.1", 0),
            HttpServerOptions::default(),
            worker_count,
            move |request| {
                handler_seen.fetch_add(1, Ordering::SeqCst);
                HttpResponse::ok(format!("ok:{}:{}", request.method(), request.target()))
                    .with_header("Content-Type", "text/plain")
            },
        )
        .expect("bind sharded HTTP server");
        assert_eq!(server.worker_count(), worker_count, "all requested shards spawned");

        let addr = server.local_addr();
        let stop = server.stop_handle();
        let server_thread = thread::spawn(move || server.serve());
        let barrier = Arc::new(Barrier::new(client_count));

        let clients = (0..client_count)
            .map(|client_index| {
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    barrier.wait(); // release all clients at once → spread across shards
                    exercise_http_client(addr, client_index, requests_per_client)
                })
            })
            .collect::<Vec<_>>();

        for client in clients {
            client
                .join()
                .expect("sharded client thread")
                .expect("sharded client");
        }

        stop.stop();
        server_thread
            .join()
            .expect("sharded server thread")
            .expect("sharded server result");
        assert_eq!(
            seen_requests.load(Ordering::SeqCst),
            client_count * requests_per_client,
            "every request handled exactly once across all shards",
        );
    }

    /// A `MailboxHttpServer` handles requests **concurrently** on a SINGLE reactor
    /// by submitting them to its worker pool (WEB01b-1a). Proven deterministically
    /// (not by wall-clock): each handler bumps an in-flight gauge, holds briefly,
    /// and records the max simultaneous handlers. A single reactor calling the
    /// handler inline could never exceed 1; observing >= 2 proves the pool runs
    /// handlers in parallel while the lone reactor keeps accepting connections.
    /// One request per connection (`Connection: close`) — 1a's supported case;
    /// pipelined-response gating/ordering is WEB01b-1b.
    #[cfg(not(target_os = "windows"))]
    #[test]
    fn mailbox_http_server_handles_requests_concurrently() {
        let worker_count = 4;
        let client_count = 8;
        let in_flight = Arc::new(AtomicUsize::new(0));
        let max_in_flight = Arc::new(AtomicUsize::new(0));
        let handler_in_flight = Arc::clone(&in_flight);
        let handler_max = Arc::clone(&max_in_flight);

        let server = MailboxHttpServer::bind(
            "127.0.0.1",
            0,
            HttpServerOptions::default(),
            worker_count,
            move |request| {
                let now = handler_in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                handler_max.fetch_max(now, Ordering::SeqCst);
                thread::sleep(Duration::from_millis(40));
                handler_in_flight.fetch_sub(1, Ordering::SeqCst);
                HttpResponse::ok(format!("ok:{}:{}", request.method(), request.target()))
                    .with_header("Content-Type", "text/plain")
            },
        )
        .expect("bind mailbox HTTP server");

        let addr = server.local_addr();
        let serve_handle = {
            let server = server.clone();
            thread::spawn(move || server.serve())
        };
        // Give the reactor a moment to start accepting.
        thread::sleep(Duration::from_millis(50));

        // A realistic single-request client: connect, then (after the barrier)
        // write one `Connection: close` request and read the response to EOF —
        // WITHOUT half-closing the write side first (a client that `shutdown`s
        // its write half before reading would race the deferred write against the
        // FIN-driven close; real HTTP clients keep the connection open until they
        // have read the response).
        let barrier = Arc::new(Barrier::new(client_count));
        let clients = (0..client_count)
            .map(|client_index| {
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || -> io::Result<()> {
                    let mut stream = TcpStream::connect(addr)?;
                    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
                    barrier.wait(); // release together so handlers overlap in the pool
                    write!(
                        stream,
                        "GET /work/{client_index} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
                    )?;
                    let mut response = Vec::new();
                    stream.read_to_end(&mut response)?; // server closes after the response
                    let text = String::from_utf8_lossy(&response);
                    if !text.starts_with("HTTP/1.1 200") {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            format!("expected 200, got: {text}"),
                        ));
                    }
                    Ok(())
                })
            })
            .collect::<Vec<_>>();

        for client in clients {
            client
                .join()
                .expect("mailbox client thread")
                .expect("mailbox client");
        }

        let observed_max = max_in_flight.load(Ordering::SeqCst);
        server.stop();
        let _ = serve_handle.join();
        assert!(
            observed_max >= 2,
            "expected concurrent handler execution via the pool on a single reactor, but the \
             max observed in-flight handlers was {observed_max} (inline dispatch never exceeds 1)",
        );
    }

    /// Blank lines are not a head, but they count against its limit.
    #[cfg(not(target_os = "windows"))]
    #[test]
    fn mailbox_http_server_answers_a_flood_of_blank_lines() {
        let options = HttpServerOptions {
            max_request_head_bytes: 256,
            ..HttpServerOptions::default()
        };
        let server =
            MailboxHttpServer::bind("127.0.0.1", 0, options, 1, |_| HttpResponse::ok("never"))
                .expect("bind mailbox HTTP server");
        let addr = server.local_addr();
        let serve_handle = {
            let server = server.clone();
            thread::spawn(move || server.serve())
        };
        let mut stream = TcpStream::connect(addr).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("timeout");
        stream.write_all(&b"\r\n".repeat(200)).expect("write");
        let mut reply = [0u8; 13];
        stream.read_exact(&mut reply).expect("reply");
        assert_eq!(&reply, b"HTTP/1.1 413 ");
        server.stop();
        let _ = serve_handle.join();
    }

    /// WEB01b-1b: a `MailboxHttpServer` writes a **pipelined** connection's
    /// responses in REQUEST order, even though the (unordered) worker pool
    /// finishes them out of order. Determinism: the handler for request `k` sleeps
    /// `(n-1-k)*30ms`, so the LAST pipelined request finishes FIRST in the pool.
    /// Without the per-connection reorder buffer the client would read the bodies
    /// reversed; with it (WEB01b-1b's `ordered_responses`), they come back
    /// `r0, r1, …, r{n-1}` — the request order.
    #[cfg(not(target_os = "windows"))]
    #[test]
    fn mailbox_http_server_preserves_pipelined_response_order() {
        // Split a raw byte stream of back-to-back HTTP/1 responses into the body
        // of each, in wire order, using each response's Content-Length.
        fn parse_http_bodies(raw: &[u8]) -> Vec<String> {
            fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
                haystack.windows(needle.len()).position(|w| w == needle)
            }
            let mut bodies = Vec::new();
            let mut pos = 0;
            while pos < raw.len() {
                let rest = &raw[pos..];
                let Some(boundary) = find(rest, b"\r\n\r\n") else {
                    break;
                };
                let head = String::from_utf8_lossy(&rest[..boundary]);
                let content_length = head
                    .lines()
                    .find_map(|line| {
                        line.trim()
                            .to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|value| value.trim().parse::<usize>().unwrap_or(0))
                    })
                    .unwrap_or(0);
                let body_start = pos + boundary + 4;
                let body_end = body_start + content_length;
                if body_end > raw.len() {
                    break;
                }
                bodies.push(String::from_utf8_lossy(&raw[body_start..body_end]).into_owned());
                pos = body_end;
            }
            bodies
        }

        let worker_count = 4;
        let n = 4usize;

        let server = MailboxHttpServer::bind(
            "127.0.0.1",
            0,
            HttpServerOptions::default(),
            worker_count,
            move |request| {
                // "/rK" → sleep longer for smaller K, so completion order is reversed.
                let k: usize = request
                    .target()
                    .trim_start_matches("/r")
                    .parse()
                    .unwrap_or(0);
                thread::sleep(Duration::from_millis(((n - 1 - k) * 30) as u64));
                HttpResponse::ok(format!("r{k}")).with_header("Content-Type", "text/plain")
            },
        )
        .expect("bind mailbox HTTP server");

        let addr = server.local_addr();
        let serve_handle = {
            let server = server.clone();
            thread::spawn(move || server.serve())
        };
        thread::sleep(Duration::from_millis(50));

        // One connection; all N requests pipelined in a single write (keep-alive,
        // the last carrying `Connection: close` so the server closes after the
        // final response and we can read to EOF).
        let mut stream = TcpStream::connect(addr).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut pipelined = String::new();
        for k in 0..n {
            let close = if k == n - 1 { "Connection: close\r\n" } else { "" };
            pipelined.push_str(&format!("GET /r{k} HTTP/1.1\r\nHost: localhost\r\n{close}\r\n"));
        }
        stream
            .write_all(pipelined.as_bytes())
            .expect("write pipelined requests");

        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).expect("read all responses");

        let bodies = parse_http_bodies(&raw);
        server.stop();
        let _ = serve_handle.join();

        let expected: Vec<String> = (0..n).map(|k| format!("r{k}")).collect();
        assert_eq!(
            bodies, expected,
            "pipelined responses must be written in request order despite out-of-order \
             completion (got {bodies:?})",
        );
    }
}

#[cfg(test)]
mod policy_tests {
    use super::*;

    fn connection() -> TcpConnectionInfo {
        TcpConnectionInfo {
            id: tcp_runtime::ConnectionId(1),
            peer_addr: SocketAddr::from(([127, 0, 0, 1], 5000)),
            local_addr: SocketAddr::from(([127, 0, 0, 1], 80)),
        }
    }

    fn strict() -> HttpPolicy {
        HttpPolicy {
            strict_framing: true,
            head_check: Some(Arc::new(|_, head| {
                head.header("X-No").map(|_| HttpResponse::new(403, "no"))
            })),
            error_response: Some(Arc::new(|error| HttpResponse::new(400, error.to_string()))),
            expect_continue: true,
            one_request_per_connection: true,
        }
    }

    /// Feed `chunks` to a fresh connection; return what was written, and how
    /// many requests reached the handler.
    fn run(policy: HttpPolicy, chunks: &[&str]) -> (String, usize) {
        let seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = Arc::clone(&seen);
        let handler: HttpHandler = Arc::new(move |_| {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            HttpResponse::ok("done")
        });
        let mut state = HttpConnectionState::with_policy(&HttpServerOptions::default(), policy);
        let mut out = Vec::new();
        for chunk in chunks {
            out.extend(
                state
                    .receive(connection(), chunk.as_bytes(), &handler)
                    .write,
            );
        }
        let seen = seen.load(std::sync::atomic::Ordering::SeqCst);
        (String::from_utf8(out).expect("utf8"), seen)
    }

    #[test]
    fn ambiguous_framing_never_reaches_the_handler() {
        for (request, why) in [
            ("GET / HTTP/1.1\nHost: a\n\n", "malformed request"),
            ("GET  / HTTP/1.1\r\nHost: a\r\n\r\n", "malformed request"),
            ("GET / HTTP/1.1\r\nHost : a\r\n\r\n", "malformed request"),
            (
                "GET / HTTP/1.1\r\nHost: a\r\n x\r\n\r\n",
                "invalid HTTP/1 header",
            ),
            (
                "GET / HTTP/1.1\r\nHost: a\u{1}\r\n\r\n",
                "malformed request",
            ),
            ("GET / HTTP/2.0\r\nHost: a\r\n\r\n", "HTTP/1.0 and"),
            (
                "POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: gzip\r\n\r\n",
                "transfer-encoding",
            ),
            (
                "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 0\r\nContent-Length: 0\r\n\r\n",
                "repeated content-length",
            ),
            (
                "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: +0\r\n\r\n",
                "bad content-length",
            ),
            ("GET / HTTP/1.1\r\n\r\n", "needs a Host"),
            (
                "GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n",
                "repeated host",
            ),
        ] {
            let (reply, seen) = run(strict(), &[request]);
            assert!(reply.contains(why), "{request:?}: {reply}");
            assert!(reply.contains("Connection: close"), "{reply}");
            assert_eq!(seen, 0, "{request:?}");
        }
        assert_eq!(run(strict(), &["GET / HTTP/1.0\r\n\r\n"]).1, 1);
    }

    #[test]
    fn a_refused_head_is_answered_before_its_body_and_without_100() {
        let head = "POST / HTTP/1.1\r\nHost: a\r\nX-No: 1\r\nExpect: 100-continue\r\nContent-Length: 4\r\n\r\n";
        let (reply, seen) = run(strict(), &[head, "body"]);
        assert!(reply.starts_with("HTTP/1.1 403 Forbidden"), "{reply}");
        assert!(!reply.contains("100 Continue"));
        assert_eq!(seen, 0);
    }

    #[test]
    fn strict_framing_takes_only_the_two_versions_as_written() {
        let ask =
            |version: &str| run(strict(), &[&format!("GET / {version}\r\nHost: a\r\n\r\n")]).0;
        for version in ["HTTP/1.0", "HTTP/1.1"] {
            assert!(ask(version).starts_with("HTTP/1.1 200 "), "{version}");
        }
        for version in ["HTTP/01.1", "HTTP/1.01", "HTTP/+1.1", "HTTP/1.+1"] {
            assert!(
                ask(version).ends_with("only HTTP/1.0 and HTTP/1.1"),
                "{version}"
            );
        }
    }

    #[test]
    fn continue_is_sent_once_and_only_one_request_is_served() {
        let head =
            "POST / HTTP/1.1\r\nHost: a\r\nExpect: 100-continue\r\nContent-Length: 4\r\n\r\n";
        let next = "bodyGET / HTTP/1.1\r\nHost: a\r\n\r\n";
        let (reply, seen) = run(strict(), &[head, "", next, next]);
        assert_eq!(reply.matches("100 Continue").count(), 1);
        assert_eq!(reply.matches("200 OK").count(), 1);
        assert_eq!(seen, 1);
    }

    #[test]
    fn an_oversized_body_is_called_that_before_the_host_is_judged() {
        let head = "POST / HTTP/1.1\r\nContent-Length: 999999999\r\n\r\n";
        assert!(run(strict(), &[head]).0.contains("too large"));
    }

    #[test]
    fn the_head_is_judged_once_however_the_body_arrives() {
        let checks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = Arc::clone(&checks);
        let policy = HttpPolicy {
            head_check: Some(Arc::new(move |_, _| {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                None
            })),
            ..strict()
        };
        let head = "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 4\r\n\r\n";
        assert_eq!(run(policy, &[head, "b", "o", "d", "y"]).1, 1);
        assert_eq!(checks.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn the_default_policy_is_the_old_behaviour() {
        let two = "GET / HTTP/1.1\n\nGET / HTTP/1.1\n\n";
        assert_eq!(run(HttpPolicy::default(), &[two]).1, 2);
    }

    /// A state with a small head limit, and what feeding it `chunks` for ever
    /// does: the most it ever buffered, and the reply that closed it.
    fn flood(policy: HttpPolicy, first: &[u8], then: &[u8]) -> (usize, String) {
        let options = HttpServerOptions {
            max_request_head_bytes: 256,
            ..HttpServerOptions::default()
        };
        let mut state = HttpConnectionState::with_policy(&options, policy);
        let handler: HttpHandler = Arc::new(|_| HttpResponse::ok("never"));
        let mut most = 0;
        let mut chunk = first;
        for _ in 0..1_000 {
            let result = state.receive(connection(), chunk, &handler);
            most = most.max(state.buffer.len());
            if result.close {
                return (most, String::from_utf8(result.write).expect("utf8"));
            }
            chunk = then;
        }
        panic!("still open after 1,000 chunks, {most} bytes buffered");
    }

    #[test]
    fn endless_blank_lines_are_bounded_and_answered() {
        let (most, reply) = flood(HttpPolicy::default(), b"\r\n", b"\r\n");
        assert!(most <= 256, "{most}");
        assert!(reply.starts_with("HTTP/1.1 413 "), "{reply}");
    }

    #[test]
    fn an_endless_line_after_blank_lines_is_bounded_and_answered() {
        let (most, reply) = flood(HttpPolicy::default(), b"\n\n", b"aaaaaaaa");
        assert!(most <= 256, "{most}");
        assert!(reply.starts_with("HTTP/1.1 413 "), "{reply}");
    }

    #[test]
    fn strict_framing_refuses_a_leading_line_ending_at_once() {
        for first in [&b"\r\n"[..], b"\n", b"\r"] {
            let (most, reply) = flood(strict(), first, b"x");
            assert_eq!(most, 0);
            assert!(reply.starts_with("HTTP/1.1 400 "), "{reply}");
        }
    }

    /// The search for the end of a head goes on from where it stopped, and
    /// finds what a search of the whole buffer at once would.
    #[test]
    fn the_head_scan_resumes_where_it_stopped() {
        for input in [
            &b"GET / HTTP/1.1\r\nA: b\r\n\r\n"[..],
            b"\r\n\nGET / HTTP/1.1\nA: b\n\n",
            b"GET / HTTP/1.1\r\n\r\r\n",
            b"\r\n\r\n\r\n",
        ] {
            let mut scan = HeadScan::default();
            let mut ended = None;
            for length in 1..=input.len() {
                if scan.complete(&input[..length]) {
                    ended = Some(length);
                    break;
                }
                assert_eq!(scan.scanned, length, "every byte is looked at once");
            }
            let parsed = parse_request_head(input).ok().map(|p| p.body_offset);
            assert_eq!(ended, parsed, "{input:?}");
        }
    }
}
