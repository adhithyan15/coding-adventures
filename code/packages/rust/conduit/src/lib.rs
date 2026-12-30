//! # conduit
//!
//! Rust-native Conduit web framework facade over `web-core`.
//!
//! This crate is the Rust sibling of the Ruby, Python, Lua, TypeScript, and
//! Elixir Conduit ports. It keeps the same small web-framework surface while
//! letting Rust users stay entirely in Rust:
//!
//! ```rust,no_run
//! use conduit::{html, Application, Server};
//!
//! let mut app = Application::new();
//! app.get("/", |_| html("<h1>Hello from Conduit!</h1>"));
//!
//! let mut server = Server::bind("127.0.0.1", 3000, app).unwrap();
//! server.serve().unwrap();
//! ```

use std::borrow::Cow;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::str::Utf8Error;
use std::sync::Arc;

pub use embeddable_http_server::{HttpRequest, HttpServerOptions};
use tcp_runtime::{PlatformError, ShardedStopHandle, StopHandle};
use web_core::{LogLevel, WebApp, WebRequest, WebResponse};

pub use web_core::{
    serialize_response, ConnectionPolicy, HeadCheck, HttpPolicy, HttpResponse, HttpServerError,
};

/// Request type exposed to Rust Conduit handlers.
pub type Request = WebRequest;

/// Response type returned by Rust Conduit handlers.
pub type Response = WebResponse;

/// Handler function accepted by routes.
pub type Handler = Arc<dyn Fn(&Request) -> Response + Send + Sync + 'static>;

/// Registered route metadata for inspection and docs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteInfo {
    pub method: String,
    pub pattern: String,
}

/// Sinatra-style application facade over `web_core::WebApp`.
pub struct Application {
    inner: WebApp,
    settings: HashMap<String, String>,
    routes: Vec<RouteInfo>,
}

impl Application {
    /// Create an empty Conduit application.
    pub fn new() -> Self {
        Self {
            inner: WebApp::new(),
            settings: HashMap::new(),
            routes: Vec::new(),
        }
    }

    /// Store an application setting.
    pub fn set(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.settings.insert(key.into(), value.into());
    }

    /// Read an application setting.
    pub fn setting(&self, key: &str) -> Option<&str> {
        self.settings.get(key).map(String::as_str)
    }

    /// All application settings.
    pub fn settings(&self) -> &HashMap<String, String> {
        &self.settings
    }

    /// Registered routes in insertion order.
    pub fn routes(&self) -> &[RouteInfo] {
        &self.routes
    }

    /// Register a handler for an arbitrary HTTP method.
    pub fn route(
        &mut self,
        method: impl Into<String>,
        pattern: &str,
        handler: impl Fn(&Request) -> Response + Send + Sync + 'static,
    ) {
        let method = method.into().to_ascii_uppercase();
        self.routes.push(RouteInfo {
            method: method.clone(),
            pattern: pattern.to_string(),
        });
        self.inner.add(method, pattern, handler);
    }

    pub fn get(
        &mut self,
        pattern: &str,
        handler: impl Fn(&Request) -> Response + Send + Sync + 'static,
    ) {
        self.route("GET", pattern, handler);
    }

    pub fn post(
        &mut self,
        pattern: &str,
        handler: impl Fn(&Request) -> Response + Send + Sync + 'static,
    ) {
        self.route("POST", pattern, handler);
    }

    pub fn put(
        &mut self,
        pattern: &str,
        handler: impl Fn(&Request) -> Response + Send + Sync + 'static,
    ) {
        self.route("PUT", pattern, handler);
    }

    pub fn delete(
        &mut self,
        pattern: &str,
        handler: impl Fn(&Request) -> Response + Send + Sync + 'static,
    ) {
        self.route("DELETE", pattern, handler);
    }

    pub fn patch(
        &mut self,
        pattern: &str,
        handler: impl Fn(&Request) -> Response + Send + Sync + 'static,
    ) {
        self.route("PATCH", pattern, handler);
    }

    /// Register a before filter.
    ///
    /// Return `Some(response)` to short-circuit the request before route lookup,
    /// or `None` to continue.
    pub fn before(&mut self, hook: impl Fn(&Request) -> Option<Response> + Send + Sync + 'static) {
        self.inner.before_routing(hook);
    }

    /// Register an after filter.
    ///
    /// The filter observes every response and cannot modify it. Use
    /// `after_response` when response transformation is desired.
    pub fn after(&mut self, hook: impl Fn(&Request, &Response) + Send + Sync + 'static) {
        self.inner.after_handler(move |req, res| {
            hook(req, &res);
            res
        });
    }

    /// Register a response-transforming after hook.
    pub fn after_response(
        &mut self,
        hook: impl Fn(&Request, Response) -> Response + Send + Sync + 'static,
    ) {
        self.inner.after_handler(hook);
    }

    /// Register a custom not-found handler.
    pub fn not_found(&mut self, hook: impl Fn(&Request) -> Response + Send + Sync + 'static) {
        self.inner.on_not_found(hook);
    }

    /// Register a custom method-not-allowed handler.
    pub fn method_not_allowed(
        &mut self,
        hook: impl Fn(&Request) -> Response + Send + Sync + 'static,
    ) {
        self.inner.on_method_not_allowed(hook);
    }

    /// Register a custom handler-panic recovery hook.
    pub fn on_error(&mut self, hook: impl Fn(&Request, &str) -> Response + Send + Sync + 'static) {
        self.inner.on_handler_error(hook);
    }

    /// Register a structured log hook.
    pub fn on_log(
        &mut self,
        hook: impl Fn(LogLevel, &str, &HashMap<String, String>) + Send + Sync + 'static,
    ) {
        self.inner.on_log(hook);
    }

    /// Handle a raw HTTP request. Useful for tests and embedded runtimes.
    pub fn handle(&self, request: HttpRequest) -> HttpResponse {
        self.inner.handle(request)
    }

    /// Consume the facade and return the underlying `web-core` app.
    pub fn into_web_app(self) -> WebApp {
        self.inner
    }
}

impl Default for Application {
    fn default() -> Self {
        Self::new()
    }
}

/// Extension helpers for Conduit requests.
pub trait RequestExt {
    fn param(&self, name: &str) -> Option<&str>;
    fn query(&self, name: &str) -> Option<&str>;
    fn body_text(&self) -> Result<&str, Utf8Error>;
    fn body_text_lossy(&self) -> Cow<'_, str>;
}

impl RequestExt for Request {
    fn param(&self, name: &str) -> Option<&str> {
        self.route_params.get(name).map(String::as_str)
    }

    fn query(&self, name: &str) -> Option<&str> {
        self.query_params.get(name).map(String::as_str)
    }

    fn body_text(&self) -> Result<&str, Utf8Error> {
        std::str::from_utf8(self.body())
    }

    fn body_text_lossy(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(self.body())
    }
}

/// Build a plain-text response.
pub fn text(body: impl Into<String>) -> Response {
    WebResponse::text(body)
}

/// Build a plain-text response with an explicit status.
pub fn text_status(status: u16, body: impl Into<String>) -> Response {
    WebResponse::new(status, body.into().into_bytes())
        .with_content_type("text/plain; charset=utf-8")
}

/// Build an HTML response.
pub fn html(body: impl Into<String>) -> Response {
    html_status(200, body)
}

/// Build an HTML response with an explicit status.
pub fn html_status(status: u16, body: impl Into<String>) -> Response {
    WebResponse::new(status, body.into().into_bytes()).with_content_type("text/html; charset=utf-8")
}

/// Build a JSON response from pre-serialized JSON bytes or text.
pub fn json(body: impl AsRef<[u8]>) -> Response {
    WebResponse::json(body.as_ref().to_vec())
}

/// Build a JSON response with an explicit status.
pub fn json_status(status: u16, body: impl AsRef<[u8]>) -> Response {
    WebResponse::new(status, body.as_ref().to_vec()).with_content_type("application/json")
}

/// Build a redirect response.
pub fn redirect(location: impl Into<String>, status: u16) -> Response {
    WebResponse::new(status, Vec::new()).with_header("location", location)
}

/// Build an early-return response.
///
/// In Rust this is just a response value, so route handlers can return it and
/// before filters can wrap it in `Some(...)`.
pub fn halt(status: u16, body: impl Into<String>) -> Response {
    text_status(status, body)
}

/// Escape a string for inclusion in hand-built JSON.
///
/// Conduit intentionally avoids taking a JSON serializer dependency in this
/// facade. Higher-level apps can use their preferred serializer and pass the
/// resulting bytes to `json`.
pub fn escape_json_string(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if c <= '\u{1f}' => {
                out.push_str("\\u");
                out.push_str(&format!("{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(target_os = "linux")]
type NativeServer = web_core::WebServer<transport_platform::linux::EpollTransportPlatform>;

#[cfg(any(
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
type NativeServer = web_core::WebServer<transport_platform::bsd::KqueueTransportPlatform>;

#[cfg(target_os = "windows")]
type NativeServer = web_core::WebServer<transport_platform::windows::WindowsTransportPlatform>;

/// Platform-native HTTP server for a Conduit application.
pub struct Server {
    inner: NativeServer,
}

impl Server {
    /// Bind to `host:port` with default HTTP options.
    pub fn bind(host: &str, port: u16, app: Application) -> Result<Self, PlatformError> {
        Self::bind_with_options(host, port, HttpServerOptions::default(), app)
    }

    /// Bind to `host:port` with explicit HTTP options.
    pub fn bind_with_options(
        host: &str,
        port: u16,
        options: HttpServerOptions,
        app: Application,
    ) -> Result<Self, PlatformError> {
        Self::bind_with_policy(host, port, options, HttpPolicy::default(), app)
    }

    /// Bind with a request policy as well: strict framing, a check of the head
    /// before the body is read, the server's own error replies.
    pub fn bind_with_policy(
        host: &str,
        port: u16,
        options: HttpServerOptions,
        policy: HttpPolicy,
        app: Application,
    ) -> Result<Self, PlatformError> {
        let addr = format!("{host}:{port}");
        let app = Arc::new(app.into_web_app());

        #[cfg(target_os = "linux")]
        let platform = transport_platform::linux::EpollTransportPlatform::new()?;

        #[cfg(any(
            target_os = "macos",
            target_os = "freebsd",
            target_os = "openbsd",
            target_os = "netbsd",
            target_os = "dragonfly"
        ))]
        let platform = transport_platform::bsd::KqueueTransportPlatform::new()?;

        #[cfg(target_os = "windows")]
        let platform = transport_platform::windows::WindowsTransportPlatform::new()?;

        let address = std::net::ToSocketAddrs::to_socket_addrs(&addr)
            .map_err(PlatformError::from)?
            .next()
            .ok_or_else(|| PlatformError::Io("no socket addresses resolved".into()))?;
        let inner = web_core::WebServer::bind_with_policy(
            platform,
            tcp_runtime::BindAddress::Ip(address),
            options,
            policy,
            app,
        )?;

        Ok(Self { inner })
    }

    /// Deadlines, per-peer cap and refusal replies for new connections.
    pub fn set_connection_policy(&mut self, policy: ConnectionPolicy) {
        self.inner.set_connection_policy(policy);
    }

    /// The local socket address the server bound to.
    pub fn local_addr(&self) -> SocketAddr {
        self.inner.local_addr()
    }

    /// Handle that can stop the server from another thread.
    pub fn stop_handle(&self) -> StopHandle {
        self.inner.stop_handle()
    }

    /// Serve requests until stopped.
    pub fn serve(&mut self) -> Result<(), PlatformError> {
        self.inner.serve()
    }
}

#[cfg(target_os = "linux")]
type NativeShardedServer = web_core::ShardedWebServer<transport_platform::linux::EpollTransportPlatform>;

#[cfg(any(
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
type NativeShardedServer = web_core::ShardedWebServer<transport_platform::bsd::KqueueTransportPlatform>;

#[cfg(target_os = "windows")]
type NativeShardedServer = web_core::ShardedWebServer<transport_platform::windows::WindowsTransportPlatform>;

/// A **parallel** Conduit server (WEB01a-3): the opt-in counterpart of [`Server`].
///
/// [`Server`] runs every connection on a single reactor thread. `ShardedServer`
/// dispatches across `worker_count` reactor shards (a `web_core::ShardedWebServer`),
/// so requests on different connections are handled **concurrently** — a slow or
/// CPU-bound handler no longer stalls the whole server. The application is shared
/// (`Arc`) across shards unchanged; routes, hooks, `halt`, etc. behave exactly as
/// with [`Server`], and HTTP/1.1 per-connection response ordering is preserved
/// (each connection stays on one shard).
///
/// Parallelism is **opt-in**: keep using [`Server`] for the default single-reactor
/// behaviour; reach for `ShardedServer` with `worker_count > 1` to scale across
/// cores. See `code/specs/WEB01-async-web-core.md`.
pub struct ShardedServer {
    inner: NativeShardedServer,
}

impl ShardedServer {
    /// Bind to `host:port` with `worker_count` reactor shards and default options.
    pub fn bind(
        host: &str,
        port: u16,
        worker_count: usize,
        app: Application,
    ) -> Result<Self, PlatformError> {
        Self::bind_with_options(host, port, worker_count, HttpServerOptions::default(), app)
    }

    /// Bind to `host:port` with `worker_count` reactor shards and explicit options.
    pub fn bind_with_options(
        host: &str,
        port: u16,
        worker_count: usize,
        options: HttpServerOptions,
        app: Application,
    ) -> Result<Self, PlatformError> {
        let addr = format!("{host}:{port}");
        let app = Arc::new(app.into_web_app());

        #[cfg(target_os = "linux")]
        let inner =
            web_core::ShardedWebServer::bind_epoll_sharded(addr, options, worker_count, app)?;

        #[cfg(any(
            target_os = "macos",
            target_os = "freebsd",
            target_os = "openbsd",
            target_os = "netbsd",
            target_os = "dragonfly"
        ))]
        let inner =
            web_core::ShardedWebServer::bind_kqueue_sharded(addr, options, worker_count, app)?;

        #[cfg(target_os = "windows")]
        let inner =
            web_core::ShardedWebServer::bind_windows_sharded(addr, options, worker_count, app)?;

        Ok(Self { inner })
    }

    /// The local socket address the server bound to.
    pub fn local_addr(&self) -> SocketAddr {
        self.inner.local_addr()
    }

    /// The number of reactor shards (the handler-parallelism degree).
    pub fn worker_count(&self) -> usize {
        self.inner.worker_count()
    }

    /// Handle that can stop every shard from another thread.
    pub fn stop_handle(&self) -> ShardedStopHandle {
        self.inner.stop_handle()
    }

    /// Serve requests until stopped.
    pub fn serve(&mut self) -> Result<(), PlatformError> {
        self.inner.serve()
    }
}

/// A **per-request-parallel** Conduit server (WEB01b-2): the mailbox counterpart
/// of [`ShardedServer`].
///
/// [`ShardedServer`] parallelises *by connection* (N reactor shards). `MailboxServer`
/// parallelises *by request*: a single reactor frames each request and submits it
/// to a `worker_count`-thread pool (a `web_core::MailboxWebServer`); a worker runs
/// the Conduit dispatch off the reactor thread. Routes, hooks, `halt`, etc. behave
/// exactly as with [`Server`]; the application is shared (`Arc`) across pool
/// threads unchanged.
///
/// Like [`ShardedServer`], this is **opt-in**. The platform (kqueue / epoll / IOCP)
/// is chosen internally, so binding is a single cross-platform call and the error
/// type is `std::io::Result` (the mailbox stack is `io::Error`-based) — unlike the
/// per-platform [`Server`] / [`ShardedServer`] binds. Correct and in order for
/// one-request-and-close and *sequential* keep-alive; pipelined-connection gating
/// and reordering is WEB01b-1b. See `code/specs/WEB01b-mailbox-parallelism.md`.
pub struct MailboxServer {
    inner: web_core::MailboxWebServer,
}

impl MailboxServer {
    /// Bind to `host:port` with a `worker_count`-thread handler pool and default options.
    pub fn bind(
        host: &str,
        port: u16,
        worker_count: usize,
        app: Application,
    ) -> std::io::Result<Self> {
        Self::bind_with_options(host, port, worker_count, HttpServerOptions::default(), app)
    }

    /// Bind to `host:port` with a `worker_count`-thread handler pool and explicit options.
    pub fn bind_with_options(
        host: &str,
        port: u16,
        worker_count: usize,
        options: HttpServerOptions,
        app: Application,
    ) -> std::io::Result<Self> {
        let app = Arc::new(app.into_web_app());
        let inner = web_core::MailboxWebServer::bind(host, port, options, worker_count, app)?;
        Ok(Self { inner })
    }

    /// The local socket address the server bound to.
    pub fn local_addr(&self) -> SocketAddr {
        self.inner.local_addr()
    }

    /// Whether the server is currently serving.
    pub fn is_running(&self) -> bool {
        self.inner.is_running()
    }

    /// Signal the server to stop (from this or another thread).
    pub fn stop(&self) {
        self.inner.stop();
    }

    /// Serve requests until stopped. Blocks the calling thread.
    pub fn serve(&self) -> std::io::Result<()> {
        self.inner.serve()
    }
}

impl Clone for MailboxServer {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    use embeddable_http_server::HttpRequest;
    use http_core::{Header, HttpVersion, RequestHead};
    use tcp_runtime::{ConnectionId, TcpConnectionInfo};

    use super::*;

    fn make_request(method: &str, target: &str, body: &str) -> HttpRequest {
        HttpRequest {
            connection: TcpConnectionInfo {
                id: ConnectionId(0),
                peer_addr: SocketAddr::from(([127, 0, 0, 1], 1024)),
                local_addr: SocketAddr::from(([127, 0, 0, 1], 3000)),
            },
            head: RequestHead {
                method: method.to_string(),
                target: target.to_string(),
                version: HttpVersion { major: 1, minor: 1 },
                headers: vec![
                    Header {
                        name: "Host".into(),
                        value: "localhost".into(),
                    },
                    Header {
                        name: "Content-Length".into(),
                        value: body.len().to_string(),
                    },
                ],
            },
            body: body.as_bytes().to_vec(),
        }
    }

    fn request(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
        // Windows can report WSAECONNRESET when `Connection: close` races the
        // server's socket teardown after a response. Retry the whole request on
        // a fresh connection, matching the other in-repository HTTP test clients.
        const MAX_ATTEMPTS: usize = 5;
        let mut last_error = None;
        for _ in 0..MAX_ATTEMPTS {
            match try_request(port, method, path, body) {
                Ok(result) => return result,
                Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => {
                    last_error = Some(error);
                }
                Err(error) => panic!("http request failed: {error}"),
            }
        }
        panic!(
            "http request failed after {MAX_ATTEMPTS} attempts: {}",
            last_error.expect("at least one attempt records an error")
        )
    }

    fn try_request(
        port: u16,
        method: &str,
        path: &str,
        body: &str,
    ) -> std::io::Result<(u16, String)> {
        let mut stream = TcpStream::connect(("127.0.0.1", port))?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;

        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(req.as_bytes())?;

        let mut reader = BufReader::new(&stream);
        let mut status_line = String::new();
        reader.read_line(&mut status_line)?;
        let status = status_line
            .split_whitespace()
            .nth(1)
            .expect("status code")
            .parse()
            .expect("parse status");

        let mut content_length = 0usize;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line)?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                break;
            }
            if trimmed.to_ascii_lowercase().starts_with("content-length:") {
                content_length = trimmed
                    .split_once(':')
                    .map(|(_, value)| value.trim().parse().unwrap_or(0))
                    .unwrap_or(0);
            }
        }

        let mut body_buf = vec![0; content_length];
        reader.read_exact(&mut body_buf)?;
        Ok((status, String::from_utf8_lossy(&body_buf).into_owned()))
    }

    #[test]
    fn response_helpers_set_expected_status_and_content_type() {
        let res = html_status(201, "<h1>created</h1>");
        assert_eq!(res.status, 201);
        assert_eq!(
            res.headers,
            vec![("content-type".into(), "text/html; charset=utf-8".into())]
        );

        let res = redirect("/", 301);
        assert_eq!(res.status, 301);
        assert_eq!(res.headers, vec![("location".into(), "/".into())]);
    }

    #[test]
    fn application_routes_named_params_and_settings() {
        let mut app = Application::new();
        app.set("app_name", "Conduit");
        assert_eq!(app.setting("app_name"), Some("Conduit"));

        app.get("/hello/:name", |req| {
            text(format!("Hello {}", req.param("name").unwrap_or("world")))
        });

        assert_eq!(
            app.routes(),
            &[RouteInfo {
                method: "GET".into(),
                pattern: "/hello/:name".into()
            }]
        );

        let res = app.handle(make_request("GET", "/hello/Adhithya", ""));
        assert_eq!(res.status, 200);
        assert_eq!(res.body, b"Hello Adhithya");
    }

    #[test]
    fn before_after_not_found_and_error_hooks_work() {
        let after_count = Arc::new(AtomicUsize::new(0));
        let after_seen = Arc::clone(&after_count);

        let mut app = Application::new();
        app.before(|req| {
            if req.path() == "/down" {
                Some(halt(503, "maintenance"))
            } else {
                None
            }
        });
        app.after(move |_req, _res| {
            after_seen.fetch_add(1, Ordering::SeqCst);
        });
        app.not_found(|req| html_status(404, format!("missing {}", req.path())));
        app.on_error(|_req, msg| json_status(500, format!(r#"{{"error":"{}"}}"#, msg)));
        app.get("/", |_| text("ok"));
        app.get("/boom", |_| panic!("intentional panic"));

        let res = app.handle(make_request("GET", "/down", ""));
        assert_eq!(res.status, 503);
        assert_eq!(res.body, b"maintenance");

        let res = app.handle(make_request("GET", "/missing", ""));
        assert_eq!(res.status, 404);
        assert_eq!(res.body, b"missing /missing");

        let previous_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let res = app.handle(make_request("GET", "/boom", ""));
        std::panic::set_hook(previous_hook);
        assert_eq!(res.status, 500);
        assert_eq!(res.body, br#"{"error":"intentional panic"}"#);

        assert_eq!(after_count.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn request_extension_reads_query_and_body() {
        let mut app = Application::new();
        app.post("/echo", |req| {
            text(format!(
                "{}:{}",
                req.query("name").unwrap_or("unknown"),
                req.body_text().unwrap_or("")
            ))
        });

        let res = app.handle(make_request("POST", "/echo?name=Conduit", "hello"));
        assert_eq!(res.status, 200);
        assert_eq!(res.body, b"Conduit:hello");
    }

    #[test]
    fn server_binds_and_serves_requests() {
        let mut app = Application::new();
        app.get("/hello/:name", |req| {
            text(format!("Hello {}", req.param("name").unwrap_or("world")))
        });

        let mut server = Server::bind("127.0.0.1", 0, app).expect("bind server");
        let port = server.local_addr().port();
        let stop = server.stop_handle();

        let handle = thread::spawn(move || {
            let _ = server.serve();
        });
        thread::sleep(Duration::from_millis(20));

        let (status, body) = request(port, "GET", "/hello/Rust", "");
        assert_eq!(status, 200);
        assert_eq!(body, "Hello Rust");

        stop.stop();
        handle.join().expect("server thread joins");
    }

    #[test]
    fn json_string_escaping_handles_control_characters() {
        assert_eq!(escape_json_string("a\"b\\c\n"), "a\\\"b\\\\c\\n");
    }

    /// WEB01a-3: a `ShardedServer` dispatches Conduit handlers concurrently across
    /// its shards. Proven deterministically (not by wall-clock, which flakes under
    /// CI load): the handler bumps an in-flight gauge, holds briefly, and records
    /// the max simultaneous handlers. A single-reactor server could never exceed 1;
    /// observing >= 2 proves real cross-shard parallelism. Every concurrent request
    /// also gets a correct 200, so parallelism preserves the request/response
    /// contract through the full facade (`Application` → `WebApp` → shards).
    #[cfg(not(target_os = "windows"))]
    #[test]
    fn sharded_server_dispatches_handlers_concurrently() {
        let worker_count = 4;
        let client_count = 8;

        let in_flight = Arc::new(AtomicUsize::new(0));
        let max_in_flight = Arc::new(AtomicUsize::new(0));
        let h_in_flight = Arc::clone(&in_flight);
        let h_max = Arc::clone(&max_in_flight);

        let mut app = Application::new();
        app.get("/work", move |_| {
            let now = h_in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            h_max.fetch_max(now, Ordering::SeqCst);
            // A sleeping handler does not hold a core, so overlap is observable
            // regardless of the CI runner's core count.
            thread::sleep(Duration::from_millis(60));
            h_in_flight.fetch_sub(1, Ordering::SeqCst);
            text("ok")
        });

        let mut server =
            ShardedServer::bind("127.0.0.1", 0, worker_count, app).expect("bind sharded");
        assert_eq!(server.worker_count(), worker_count, "all requested shards spawned");
        let port = server.local_addr().port();
        let stop = server.stop_handle();
        thread::spawn(move || {
            let _ = server.serve();
        });
        thread::sleep(Duration::from_millis(20));

        let barrier = Arc::new(std::sync::Barrier::new(client_count));
        let clients: Vec<_> = (0..client_count)
            .map(|_| {
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    barrier.wait();
                    request(port, "GET", "/work", "")
                })
            })
            .collect();

        for client in clients {
            let (status, body) = client.join().expect("client thread");
            assert_eq!(status, 200);
            assert_eq!(body, "ok");
        }

        let observed_max = max_in_flight.load(Ordering::SeqCst);
        assert!(
            observed_max >= 2,
            "expected concurrent handler dispatch across shards; max in-flight was \
             {observed_max} (a single reactor would never exceed 1)",
        );

        stop.stop();
    }

    /// WEB01b-2: a `MailboxServer` dispatches Conduit handlers concurrently on a
    /// SINGLE reactor by submitting them to its worker pool (parallel *by request*,
    /// vs `ShardedServer`'s parallel *by connection*). Proven deterministically:
    /// the handler bumps an in-flight gauge, holds briefly, and records the max
    /// simultaneous handlers. A single reactor dispatching inline could never
    /// exceed 1; observing >= 2 proves the pool runs Conduit dispatch in parallel
    /// through the full facade (`Application` → `WebApp` → `MailboxWebServer` →
    /// pool). Every concurrent request also gets a correct 200.
    #[cfg(not(target_os = "windows"))]
    #[test]
    fn mailbox_server_dispatches_handlers_concurrently() {
        let worker_count = 4;
        let client_count = 8;

        let in_flight = Arc::new(AtomicUsize::new(0));
        let max_in_flight = Arc::new(AtomicUsize::new(0));
        let h_in_flight = Arc::clone(&in_flight);
        let h_max = Arc::clone(&max_in_flight);

        let mut app = Application::new();
        app.get("/work", move |_| {
            let now = h_in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            h_max.fetch_max(now, Ordering::SeqCst);
            // A sleeping handler does not hold a core, so overlap is observable
            // regardless of the CI runner's core count.
            thread::sleep(Duration::from_millis(60));
            h_in_flight.fetch_sub(1, Ordering::SeqCst);
            text("ok")
        });

        let server = MailboxServer::bind("127.0.0.1", 0, worker_count, app).expect("bind mailbox");
        let port = server.local_addr().port();
        // The server is `Clone`; serve a clone on a worker thread and stop via the
        // original (serve takes `&self` — the mailbox stack owns its threads).
        let serve = server.clone();
        thread::spawn(move || {
            let _ = serve.serve();
        });
        thread::sleep(Duration::from_millis(20));

        let barrier = Arc::new(std::sync::Barrier::new(client_count));
        let clients: Vec<_> = (0..client_count)
            .map(|_| {
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    barrier.wait();
                    request(port, "GET", "/work", "")
                })
            })
            .collect();

        for client in clients {
            let (status, body) = client.join().expect("client thread");
            assert_eq!(status, 200);
            assert_eq!(body, "ok");
        }

        let observed_max = max_in_flight.load(Ordering::SeqCst);
        server.stop();
        assert!(
            observed_max >= 2,
            "expected concurrent handler dispatch via the pool on a single reactor; max \
             in-flight was {observed_max} (inline dispatch never exceeds 1)",
        );
    }
}

#[cfg(test)]
mod policy_tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::time::Duration;

    fn ask(address: SocketAddr, request: &str) -> String {
        let mut stream = TcpStream::connect(address).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("timeout");
        stream.write_all(request.as_bytes()).expect("write");
        let mut reply = String::new();
        let _ = stream.read_to_string(&mut reply);
        reply
    }

    #[test]
    fn the_policies_reach_the_wire() {
        let mut app = Application::new();
        app.get("/", |_| text("home"));
        let policy = HttpPolicy {
            strict_framing: true,
            one_request_per_connection: true,
            ..HttpPolicy::default()
        };
        let options = HttpServerOptions::default();
        let mut server =
            Server::bind_with_policy("127.0.0.1", 0, options, policy, app).expect("bind");
        server.set_connection_policy(ConnectionPolicy {
            request_deadline: Some(Duration::from_millis(200)),
            timeout_reply: serialize_response(&HttpResponse::new(408, "late")),
            ..ConnectionPolicy::default()
        });
        let address = server.local_addr();
        let stop = server.stop_handle();
        let thread = std::thread::spawn(move || server.serve().expect("serve"));
        assert!(ask(address, "GET / HTTP/1.1\r\nHost: a\r\n\r\n").ends_with("home"));
        assert!(ask(address, "GET / HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 400"));
        assert!(ask(address, "GET / HT").starts_with("HTTP/1.1 408 Request Timeout"));
        stop.stop();
        thread.join().expect("server");
    }

    /// A redirect target often comes from the request. A line ending in it
    /// must not become a header, or a second response.
    #[test]
    fn a_line_ending_in_a_redirect_target_sends_nothing_of_it() {
        let mut app = Application::new();
        app.get("/go", |_| {
            redirect("/next\r\nSet-Cookie: stolen=1\r\n\r\n<html>", 302)
        });
        let options = HttpServerOptions::default();
        let mut server =
            Server::bind_with_policy("127.0.0.1", 0, options, HttpPolicy::default(), app)
                .expect("bind");
        let address = server.local_addr();
        let stop = server.stop_handle();
        let thread = std::thread::spawn(move || server.serve().expect("serve"));
        let reply = ask(
            address,
            "GET /go HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n",
        );
        stop.stop();
        thread.join().expect("server");
        assert!(reply.starts_with("HTTP/1.1 500 "), "{reply}");
        assert!(
            !reply.contains("Set-Cookie") && !reply.contains("<html>"),
            "{reply}"
        );
    }
}
