//! Port 2: HTTP. One request, one bounded response.
//!
//! An adapter follows **no redirects**, keeps **no cookies** and no cache.
//! A redirect would carry the bearer token somewhere nobody chose, and a
//! cookie would make two calls depend on each other in a way no test sees.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::net::{Ipv4Addr, Ipv6Addr};

use device_identity::{admit_name, MAX_TEXT_BYTES};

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
/// shows `scheme://host[:port]` at most, with `<host>` for a host name that is
/// shaped like a serial number or carries a hardware (MAC) address.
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
///   https://ZQXJ48213977.local:631/              becomes   https://<host>:631
/// ```
///
/// Printers often name themselves on a network after their serial numbers, so
/// a host name is shown only if device-identity would show it and it spells no
/// MAC address. IP addresses stay, except those that carry one.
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
    if !is_scheme(scheme) || looks_like_serial(scheme) || !is_host_port(host) || after.contains('@')
    {
        return unshown();
    }
    let (name, port) = host_and_port(host);
    if !host_may_be_shown(name) {
        return format!("{scheme}://<host>{port}");
    }
    format!("{scheme}://{host}")
}

/// `host:port` as `host` and `:port` (or nothing), after `is_host_port`.
fn host_and_port(text: &str) -> (&str, &str) {
    let end = match text.find(']') {
        Some(bracket) if text.starts_with('[') => bracket.saturating_add(1),
        _ => text.find(':').unwrap_or(text.len()),
    };
    text.split_at(end)
}

/// Would device-identity withhold `text` as a name? A text too long for it to
/// see whole counts as one it would.
fn looks_like_serial(text: &str) -> bool {
    text.len() > MAX_TEXT_BYTES || admit_name(None, text).is_none()
}

fn host_may_be_shown(host: &str) -> bool {
    if let Some(inside) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        // An IPv6 address, perhaps with a zone, which is a free name.
        let (address, zone) = match inside.split_once('%') {
            Some((address, zone)) => (address, Some(zone.strip_prefix("25").unwrap_or(zone))),
            None => (inside, None),
        };
        return address
            .parse::<Ipv6Addr>()
            .is_ok_and(|a| !holds_hardware_address(a))
            && zone.is_none_or(|zone| !looks_like_serial(zone));
    }
    // The check reads the letters and digits of the whole name as one, so a
    // label that looks like a serial makes the whole look like one too: there
    // is no need to go label by label.
    host.parse::<Ipv4Addr>().is_ok() || !(looks_like_serial(host) || spells_hardware_address(host))
}

/// Twelve hex digits in a row, `-`, `_` and `.` aside, spell a MAC address,
/// which names one unit as a serial does (`BRWAABBCCDDEEFF`, `aa-bb-..`).
/// Full-width forms count as the plain ones.
fn spells_hardware_address(host: &str) -> bool {
    let mut run = 0_usize;
    host.chars().any(|c| {
        let plain = match u32::from(c) {
            code @ 0xff01..=0xff5e => char::from_u32(code.saturating_sub(0xfee0)).unwrap_or(c),
            _ => c,
        };
        if plain.is_ascii_hexdigit() {
            run = run.saturating_add(1);
        } else if !"-_.".contains(plain) {
            run = 0;
        }
        run >= 12
    })
}

/// Link-local addresses (`fe80::/10`) are built from the interface's MAC
/// address, and so is any address with the `ff:fe` mark of that scheme.
fn holds_hardware_address(address: Ipv6Addr) -> bool {
    let [first, _, _, _, _, fifth, sixth, _] = address.segments();
    first & 0xffc0 == 0xfe80 || (fifth & 0x00ff == 0x00ff && sixth & 0xff00 == 0xfe00)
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
    // A port is a `u16`. Anything longer is not a port and may be anything.
    let port_ok = port.is_empty()
        || port.strip_prefix(':').is_some_and(|n| {
            n.len() <= 5 && n.chars().all(|c| c.is_ascii_digit()) && n.parse::<u16>().is_ok()
        });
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
