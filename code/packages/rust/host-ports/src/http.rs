//! Port 2: HTTP. One request, one bounded response.
//!
//! An adapter follows **no redirects**, keeps **no cookies** and no cache.
//! A redirect would carry the bearer token somewhere nobody chose, and a
//! cookie would make two calls depend on each other in a way no test sees.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use mono_clock::Wait;

/// The methods the service contract uses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Method {
    Get,
    Post,
}

/// One request.
///
/// `Debug` shows neither headers nor body: they carry tokens and pairing
/// codes, and a `{:?}` in a log line is how such things escape. Of the URL it
/// shows `scheme://host[:port]` at most.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// The most response bytes the caller accepts. A longer reply is
    /// [`HttpError::TooLarge`], never a truncated success.
    pub max_response: usize,
}

impl fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let url = shown_url(&self.url);
        f.debug_struct("HttpRequest")
            .field("method", &self.method)
            .field("url", &url)
            .field("headers", &self.headers.len())
            .field("body_len", &self.body.len())
            .field("max_response", &self.max_response)
            .finish()
    }
}

/// The part of a URL that is safe to print.
///
/// ```text
///   https://user:password@host:8443/path?token   becomes   https://host:8443
///   user:password@host/path                      becomes   <url>
///   https://user:pass/word@host/                 becomes   <url>
/// ```
///
/// A path may itself be a token, so it is never shown. An `@` after the
/// authority means a password with an unescaped `/`, `?` or `#` may have been
/// split in two, and then no piece of the URL can be trusted.
fn shown_url(url: &str) -> String {
    let unshown = || String::from("<url>");
    let Some((scheme, rest)) = url.split_once("://") else {
        return unshown();
    };
    let (authority, after) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    if flawed!(url_userinfo_shown) {
        return format!("{scheme}://{authority}");
    }
    // Everything before the last `@` of the authority is userinfo.
    let host = authority.rsplit('@').next().unwrap_or("");
    if !is_scheme(scheme) || !is_host_port(host) || after.contains('@') {
        return unshown();
    }
    format!("{scheme}://{host}")
}

fn is_scheme(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic())
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
}

/// `name`, `name:port`, `[address]` or `[address]:port`.
fn is_host_port(text: &str) -> bool {
    let (name_ok, port) = match text.strip_prefix('[') {
        Some(rest) => match rest.split_once(']') {
            Some((address, port)) => (
                address
                    .chars()
                    .all(|c| c.is_ascii_hexdigit() || ":.%".contains(c)),
                port,
            ),
            None => return false,
        },
        None => {
            let (name, port) = text.split_at(text.find(':').unwrap_or(text.len()));
            let named = !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || "-._".contains(c));
            (named, port)
        }
    };
    let port_ok = port.is_empty()
        || port
            .strip_prefix(':')
            .is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()));
    name_ok && port_ok
}

/// One response. `Debug` hides the body, which may hold a new token.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    /// The `Retry-After` header, when it was a number of seconds.
    pub retry_after_s: Option<u32>,
    pub body: Vec<u8>,
}

impl fmt::Debug for HttpResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpResponse")
            .field("status", &self.status)
            .field("retry_after_s", &self.retry_after_s)
            .field("body_len", &self.body.len())
            .finish()
    }
}

/// Why there is no response.
///
/// Note what an error does **not** say: that the server did nothing. After
/// `Timeout`, `Offline`, `Cancelled` or `TooLarge` the request may well have
/// been acted on, so callers repeat only what is safe to repeat.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HttpError {
    Offline,
    Dns,
    Refused,
    Tls,
    Timeout,
    TooLarge,
    Cancelled,
    Os(i64),
}

/// The HTTP port.
pub trait HttpTransport {
    /// Sends `request` and returns any response, whatever its status. An
    /// expired `wait` is `Timeout` with nothing sent.
    fn send(&mut self, request: &HttpRequest, wait: Wait) -> Result<HttpResponse, HttpError>;
}
