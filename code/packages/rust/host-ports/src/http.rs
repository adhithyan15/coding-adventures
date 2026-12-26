//! Port 2: HTTP. One request, one bounded response.
//!
//! An adapter follows **no redirects**, keeps **no cookies** and no cache.
//! A redirect would carry the bearer token somewhere nobody chose, and a
//! cookie would make two calls depend on each other in a way no test sees.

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
/// codes, and a `{:?}` in a log line is how such things escape. It also stops
/// the URL at any `?` or `#` and leaves out any `user:password@`.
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
///   https://user:password@host/path?token   becomes   https://host/path
/// ```
fn shown_url(url: &str) -> String {
    let url = url.split(['?', '#']).next().unwrap_or("");
    // Everything before the last `@` of the authority is userinfo.
    let (scheme, rest) = url.split_at(url.find("//").map_or(0, |i| i + 2));
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let host = match flawed!(url_userinfo_shown) {
        true => authority,
        false => authority.rsplit('@').next().unwrap_or(""),
    };
    let mut shown = String::from(scheme);
    shown.push_str(host);
    shown.push_str(path);
    shown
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
