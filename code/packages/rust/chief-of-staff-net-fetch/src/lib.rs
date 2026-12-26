//! # `net.fetch` — the host-mediated network operation (D18V)
//!
//! D18's leased mode ends with a step that, until this crate, nothing
//! implemented:
//!
//! ```text
//! Agent receives { vault_ref, expires_at_ms }
//! Agent passes vault_ref to an approved host operation   <-- this crate
//! Host atomically consumes the lease
//! ```
//!
//! `net.fetch` is that operation. A model asks for a URL; the daemon decides
//! whether this host may reach it, does the network work itself, and hands
//! back a bounded, masked response. When a credential is involved the model
//! only ever holds an opaque lease reference — the secret is redeemed inside
//! the daemon, written into one request header, and masked out of whatever
//! comes back.
//!
//! ## The pipeline, in the order it runs
//!
//! ```text
//!   arguments (JSON from the model)
//!        │  parse_request ............ V-R4 header allowlist, bounds, no dupes
//!        ▼
//!   FetchRequest
//!        │  NetAllowlist::authorize .. V-A1 exact net:dns + net:connect
//!        ▼
//!   Target { host, port, path }
//!        │  Resolver + is_public ..... V-R2 every address public, keep one
//!        ▼
//!   SocketAddr (checked)
//!        │  CredentialSource::redeem . V-S3/S7 only now is a lease consumed (V-S6)
//!        ▼
//!   request bytes (zeroizing) ........ V-S2 secret in exactly one header
//!        │  Transport::exchange ...... V-R1 TLS to the CHECKED address,
//!        │                             V-R5 all of it before one deadline
//!        ▼
//!   raw response (zeroizing)
//!        │  mask_echoes .............. V-S4 every echo masked IN PLACE, first
//!        │  decode_response .......... V-R5..R7 bounds, header allowlist, UTF-8
//!        ▼
//!   FetchResponse → JSON for the model
//! ```
//!
//! Every step that can refuse runs **before** the lease is consumed, so a
//! refused URL or a private address never burns the caller's credential.
//!
//! ## Why the address check lives here and not in the TLS layer
//!
//! The allowlist names *hosts*. A host is just a DNS name, and DNS answers
//! change. If the check resolved the name and the connector then resolved it
//! again, an attacker controlling an allowed domain's DNS could answer
//! "203.0.113.7" to the first lookup and "127.0.0.1" to the second — and
//! `127.0.0.1` is where the daemon's own control API listens. So the name is
//! resolved exactly once, every answer is checked, and the connection is made
//! to the checked address with the host kept only for SNI and certificate
//! verification (`tls-platform`'s `connect_addr`).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use std::fmt;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use chief_of_staff_agent_manifest::Capability;
use chief_of_staff_tool_api::{
    JsonSchema, PrivilegeTier, SchemaProperty, ToolConcurrency, ToolDefinition, ToolIdempotency,
    ToolSideEffects, ToolStability, ToolStreaming,
};
use coding_adventures_json_value::{JsonNumber, JsonValue};
use coding_adventures_zeroize::Zeroizing;
use http_core::BodyKind;
use operation_primitives::OperationHttpClient;

// ── Constants (D18V V-R5 and friends) ────────────────────────────────────────

/// The D18D tool id.
pub const NET_FETCH_TOOL_ID: &str = "net.fetch";

/// The longest one fetch may take, in seconds (V-R5).
///
/// One constant feeds both the declared `timeout_seconds` of
/// [`tool_definition`] and the deadline [`Limits::default`] enforces, so the
/// promise and the enforcement cannot drift apart.
pub const NET_FETCH_TIMEOUT_SECONDS: u32 = 45;
/// Longest accepted URL, in bytes.
pub const MAX_URL_BYTES: usize = 2048;
/// Most model-supplied request headers.
pub const MAX_REQUEST_HEADERS: usize = 16;
/// Longest model-supplied request header value, in bytes.
pub const MAX_HEADER_VALUE_BYTES: usize = 1024;
/// Largest `POST` body, in bytes.
pub const MAX_REQUEST_BODY_BYTES: usize = 64 * 1024;
/// Largest response head, in bytes.
pub const MAX_RESPONSE_HEAD_BYTES: usize = 32 * 1024;
/// Largest response body *read* from the wire, in bytes.
///
/// What reaches the model is further bounded by the tool-result codec
/// ([`body_budget`], D18V V-R5a): the whole output object must fit
/// [`MODEL_TOOL_RESULT_JSON_BYTES`] once JSON-escaped, which is usually far
/// less than this.
pub const MAX_RESPONSE_BODY_BYTES: usize = 256 * 1024;
/// The most bytes one tool result may occupy as a JSON value on the host data
/// plane.
///
/// This mirrors `MAX_MODEL_TOOL_JSON_BYTES` in
/// `chief-of-staff-host-control-protocol`. This crate does not depend on the
/// protocol crate (it would invert the layering), so a test in
/// `tests/net_fetch.rs` pins the two equal: if the codec bound moves, that
/// test fails instead of `net.fetch` silently producing results the codec
/// then refuses.
pub const MODEL_TOOL_RESULT_JSON_BYTES: usize = 64 * 1024;
/// Bytes of the output object that are not the body or the headers: the four
/// keys, the status digits, the `truncated` flag, quotes, colons, commas and
/// braces. The real figure is about 55 bytes; the rest is slack.
pub const RESULT_ENVELOPE_RESERVE_BYTES: usize = 128;
/// Longest response header value kept (D18V V-R5a); longer ones are dropped.
pub const MAX_RESPONSE_HEADER_VALUE_BYTES: usize = 1024;
/// Shortest secret that may be injected (V-S2). Below this, masking the bare
/// secret from a response would redact ordinary text.
pub const MIN_SECRET_BYTES: usize = 8;
/// Longest secret that may be injected (V-S2).
pub const MAX_SECRET_BYTES: usize = 4096;

/// Total bytes read from the wire: head, body, and slack for chunk framing.
/// Reading one byte past what a valid response could need is how truncation
/// is detected rather than silently assumed.
const MAX_WIRE_BYTES: usize = MAX_RESPONSE_HEAD_BYTES + MAX_RESPONSE_BODY_BYTES + 16 * 1024;

const DEFAULT_HTTPS_PORT: u16 = 443;
const DEFAULT_USER_AGENT: &str = "chief-of-staff-net-fetch/0.1";

/// Request headers a model may set (V-R4). The daemon owns every other one.
pub const ALLOWED_REQUEST_HEADERS: &[&str] = &[
    "accept",
    "accept-language",
    "content-type",
    "user-agent",
    "if-none-match",
    "if-modified-since",
];

/// Response headers a model may see (V-R6). `set-cookie` is the reason this
/// is an allowlist and not a denylist.
pub const ALLOWED_RESPONSE_HEADERS: &[&str] = &[
    "content-type",
    "content-length",
    "location",
    "retry-after",
    "date",
    "etag",
    "last-modified",
    "cache-control",
];

// ── Errors ───────────────────────────────────────────────────────────────────

/// A bounded, secret-free failure (D18V "Output").
///
/// Variants carry no text from the request, the response, or the network:
/// a URL can carry identifiers, a response can carry anything, and an error
/// is the path most likely to be logged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// The URL is not in the host's signed manifest.
    Unauthorized,
    /// The arguments violate the tool's contract; names the broken rule.
    InvalidRequest(&'static str),
    /// The credential could not be redeemed or used.
    CredentialRefused,
    /// The host resolved to a non-public address (or to nothing).
    AddressRefused,
    /// A socket-level failure.
    Network,
    /// TLS failed: handshake, verification, or server name.
    Tls,
    /// The response was not well-formed HTTP/1.
    Protocol,
    /// The body was not UTF-8 (V-R7).
    BinaryBody,
    /// A connect, handshake, read, or write timed out, or the fetch's total
    /// deadline passed.
    Timeout,
}

impl FetchError {
    /// The stable error kind reported to the model.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Unauthorized => "unauthorized",
            Self::InvalidRequest(_) => "invalid_request",
            Self::CredentialRefused => "credential_refused",
            Self::AddressRefused => "address_refused",
            Self::Network => "network",
            Self::Tls => "tls",
            Self::Protocol => "protocol",
            Self::BinaryBody => "binary_body",
            Self::Timeout => "timeout",
        }
    }
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRequest(why) => write!(f, "net.fetch invalid_request: {why}"),
            other => write!(f, "net.fetch {}", other.kind()),
        }
    }
}

impl std::error::Error for FetchError {}

// ── The request ──────────────────────────────────────────────────────────────

/// `GET` or `POST`, the only methods D18V admits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// `GET`.
    Get,
    /// `POST`, with an optional body.
    Post,
}

impl Method {
    fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
        }
    }
}

/// The one header a credential may be written into (V-S2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CredentialHeader {
    /// `authorization`.
    Authorization,
    /// `x-api-key`.
    XApiKey,
    /// `x-auth-token`.
    XAuthToken,
}

impl CredentialHeader {
    fn as_str(self) -> &'static str {
        match self {
            Self::Authorization => "authorization",
            Self::XApiKey => "x-api-key",
            Self::XAuthToken => "x-auth-token",
        }
    }
}

/// The optional scheme word placed before the secret (V-S2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CredentialScheme {
    /// `Bearer <secret>`.
    Bearer,
    /// `Basic <secret>`.
    Basic,
    /// `Token <secret>`.
    Token,
}

impl CredentialScheme {
    fn as_str(self) -> &'static str {
        match self {
            Self::Bearer => "Bearer",
            Self::Basic => "Basic",
            Self::Token => "Token",
        }
    }
}

/// Where a leased secret goes, and which lease it is.
#[derive(Clone, PartialEq, Eq)]
pub struct CredentialSpec {
    /// The opaque receipt from `vault.request_lease`. A bearer reference, so
    /// it is redacted from `Debug`.
    pub vault_ref: String,
    /// The header that receives the secret.
    pub header: CredentialHeader,
    /// An optional scheme word.
    pub scheme: Option<CredentialScheme>,
}

impl fmt::Debug for CredentialSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CredentialSpec")
            .field("vault_ref", &"<redacted>")
            .field("header", &self.header)
            .field("scheme", &self.scheme)
            .finish()
    }
}

/// A validated `net.fetch` call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchRequest {
    /// The absolute `https://` URL.
    pub url: String,
    /// The method.
    pub method: Method,
    /// Model-supplied headers, lowercased, all from [`ALLOWED_REQUEST_HEADERS`].
    pub headers: Vec<(String, String)>,
    /// The `POST` body.
    pub body: Option<String>,
    /// The leased credential, if any.
    pub credential: Option<CredentialSpec>,
}

/// Validate the model's arguments into a [`FetchRequest`].
///
/// Duplicate keys are refused at every level. `JsonValue::Object` keeps them,
/// and a duplicate is how two components end up reading two different values
/// from "the same" field.
pub fn parse_request(arguments: &JsonValue) -> Result<FetchRequest, FetchError> {
    let top = object(arguments, "arguments must be an object")?;
    reject_unknown(
        top,
        &["url", "method", "headers", "body", "credential"],
        "unknown argument",
    )?;

    let url = required_string(top, "url")?;
    if url.len() > MAX_URL_BYTES {
        return Err(FetchError::InvalidRequest("url is longer than 2048 bytes"));
    }
    let method = match required_string(top, "method")? {
        "GET" => Method::Get,
        "POST" => Method::Post,
        _ => return Err(FetchError::InvalidRequest("method must be GET or POST")),
    };

    let mut headers = Vec::new();
    if let Some(value) = optional(top, "headers")? {
        let entries = object(value, "headers must be an object")?;
        if entries.len() > MAX_REQUEST_HEADERS {
            return Err(FetchError::InvalidRequest("more than 16 headers"));
        }
        for (name, value) in entries {
            let name = name.to_ascii_lowercase();
            if !ALLOWED_REQUEST_HEADERS.contains(&name.as_str()) {
                return Err(FetchError::InvalidRequest("header is not allowed"));
            }
            if headers.iter().any(|(existing, _)| existing == &name) {
                return Err(FetchError::InvalidRequest("duplicate header"));
            }
            let JsonValue::String(value) = value else {
                return Err(FetchError::InvalidRequest("header values must be strings"));
            };
            validate_header_value(value, MAX_HEADER_VALUE_BYTES)?;
            headers.push((name, value.clone()));
        }
    }

    let body = match optional(top, "body")? {
        None => None,
        Some(JsonValue::String(body)) => {
            if method != Method::Post {
                return Err(FetchError::InvalidRequest("only POST may carry a body"));
            }
            if body.len() > MAX_REQUEST_BODY_BYTES {
                return Err(FetchError::InvalidRequest("body is larger than 64 KiB"));
            }
            Some(body.clone())
        }
        Some(_) => return Err(FetchError::InvalidRequest("body must be a string")),
    };

    let credential = match optional(top, "credential")? {
        None => None,
        Some(value) => Some(parse_credential(value)?),
    };

    Ok(FetchRequest {
        url: url.to_string(),
        method,
        headers,
        body,
        credential,
    })
}

fn parse_credential(value: &JsonValue) -> Result<CredentialSpec, FetchError> {
    let fields = object(value, "credential must be an object")?;
    reject_unknown(
        fields,
        &["vault_ref", "header", "scheme"],
        "unknown credential field",
    )?;
    let vault_ref = required_string(fields, "vault_ref")?;
    if vault_ref.is_empty() || vault_ref.len() > 512 {
        return Err(FetchError::InvalidRequest(
            "vault_ref length is out of range",
        ));
    }
    let header = match required_string(fields, "header")? {
        "authorization" => CredentialHeader::Authorization,
        "x-api-key" => CredentialHeader::XApiKey,
        "x-auth-token" => CredentialHeader::XAuthToken,
        _ => {
            return Err(FetchError::InvalidRequest(
                "credential header must be authorization, x-api-key, or x-auth-token",
            ))
        }
    };
    let scheme = match optional(fields, "scheme")? {
        None => None,
        Some(JsonValue::String(scheme)) => Some(match scheme.as_str() {
            "Bearer" => CredentialScheme::Bearer,
            "Basic" => CredentialScheme::Basic,
            "Token" => CredentialScheme::Token,
            _ => {
                return Err(FetchError::InvalidRequest(
                    "scheme must be Bearer, Basic, or Token",
                ))
            }
        }),
        Some(_) => return Err(FetchError::InvalidRequest("scheme must be a string")),
    };
    Ok(CredentialSpec {
        vault_ref: vault_ref.to_string(),
        header,
        scheme,
    })
}

/// CR, LF and NUL are how one header becomes two (request smuggling); other
/// control characters have no business in a header either.
fn validate_header_value(value: &str, limit: usize) -> Result<(), FetchError> {
    if value.len() > limit {
        return Err(FetchError::InvalidRequest("header value is too long"));
    }
    if value.bytes().any(|b| b.is_ascii_control() && b != b'\t') {
        return Err(FetchError::InvalidRequest(
            "header value contains a control character",
        ));
    }
    Ok(())
}

type Fields = [(String, JsonValue)];

fn object<'a>(value: &'a JsonValue, why: &'static str) -> Result<&'a Fields, FetchError> {
    let JsonValue::Object(fields) = value else {
        return Err(FetchError::InvalidRequest(why));
    };
    // Bound before the quadratic duplicate scan below.
    if fields.len() > 32 {
        return Err(FetchError::InvalidRequest("too many fields"));
    }
    for (index, (key, _)) in fields.iter().enumerate() {
        if fields[..index].iter().any(|(earlier, _)| earlier == key) {
            return Err(FetchError::InvalidRequest("duplicate key"));
        }
    }
    Ok(fields)
}

fn reject_unknown(fields: &Fields, known: &[&str], why: &'static str) -> Result<(), FetchError> {
    if fields.iter().any(|(key, _)| !known.contains(&key.as_str())) {
        return Err(FetchError::InvalidRequest(why));
    }
    Ok(())
}

fn optional<'a>(fields: &'a Fields, name: &str) -> Result<Option<&'a JsonValue>, FetchError> {
    Ok(fields
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
        .filter(|value| !matches!(value, JsonValue::Null)))
}

fn required_string<'a>(fields: &'a Fields, name: &'static str) -> Result<&'a str, FetchError> {
    match optional(fields, name)? {
        Some(JsonValue::String(value)) => Ok(value),
        Some(_) => Err(FetchError::InvalidRequest("expected a string")),
        None => Err(FetchError::InvalidRequest("a required argument is missing")),
    }
}

// ── Authorization (V-A1) ─────────────────────────────────────────────────────

/// Where an authorized request goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// The lowercased DNS host, also the TLS server name.
    pub host: String,
    /// The TCP port.
    pub port: u16,
    /// The origin-form request target (`/path?query`).
    pub path_and_query: String,
}

/// The `net` slice of one host's signed manifest.
///
/// Built only from capabilities that came out of a verified package (V-A2 is
/// the daemon's job); this type trusts what it is given and enforces it
/// exactly, through `operation-primitives`' allowlist rather than a second
/// implementation of the same matching rules.
#[derive(Clone, Debug)]
pub struct NetAllowlist {
    client: OperationHttpClient,
}

impl NetAllowlist {
    /// Build the allowlist, or `None` when the manifest grants no network at
    /// all (V-A3: such a host is not offered the tool).
    ///
    /// A malformed `net` target in a signed manifest is an error, not a
    /// silently skipped entry.
    pub fn from_capabilities(capabilities: &[Capability]) -> Result<Option<Self>, FetchError> {
        let mut dns = Vec::new();
        let mut connect = Vec::new();
        for capability in capabilities.iter().filter(|c| c.category == "net") {
            match capability.action.as_str() {
                "dns" => dns.push(capability.target.as_str()),
                "connect" => connect.push(capability.target.as_str()),
                _ => {}
            }
        }
        if connect.is_empty() {
            return Ok(None);
        }
        OperationHttpClient::from_compiled_allowlist(&dns, &connect)
            .map(|client| Some(Self { client }))
            .map_err(|_| {
                FetchError::InvalidRequest("the signed manifest has a malformed net target")
            })
    }

    /// Check a URL against the manifest (V-A1), and refuse IP-literal hosts.
    pub fn authorize(&self, url: &str) -> Result<Target, FetchError> {
        let preflight = self
            .client
            .preflight_get(url)
            .map_err(|_| FetchError::Unauthorized)?;
        // The allowlist accepts any exact name, including one that happens to
        // be an IP literal. D18V requires a DNS name: an address skips the
        // resolution step the public-address check hangs off.
        if preflight.host().parse::<IpAddr>().is_ok() {
            return Err(FetchError::Unauthorized);
        }
        let path_and_query = if preflight.path_and_query().is_empty() {
            "/".to_string()
        } else {
            preflight.path_and_query().to_string()
        };
        Ok(Target {
            host: preflight.host().to_string(),
            port: preflight.port(),
            path_and_query,
        })
    }
}

// ── Addresses (V-R2) ─────────────────────────────────────────────────────────

/// Is this an address `net.fetch` may connect to?
///
/// The refusals, and why each one matters to a daemon that also listens
/// locally:
///
/// | range | why refused |
/// |---|---|
/// | loopback `127/8`, `::1` | the daemon's own control API |
/// | private `10/8` `172.16/12` `192.168/16`, ULA `fc00::/7` | the owner's LAN |
/// | link-local `169.254/16`, `fe80::/10` | cloud metadata endpoints |
/// | CGNAT `100.64/10` | carrier-internal |
/// | unspecified, broadcast, multicast | not a server |
/// | documentation, benchmarking, reserved | not a server |
/// | IPv4-mapped/compatible IPv6 | the v4 rules, smuggled through v6 |
pub fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_v4(v4);
            }
            is_public_v6(v6)
        }
    }
}

fn is_public_v4(v4: Ipv4Addr) -> bool {
    let [a, b, c, _] = v4.octets();
    !(v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.is_multicast()
        || v4.is_documentation()
        || a == 0                                   // "this network"
        || (a == 100 && (64..=127).contains(&b))    // CGNAT
        || (a == 192 && b == 0 && c == 0)           // IETF protocol assignments
        || (a == 198 && (b == 18 || b == 19))       // benchmarking
        || a >= 240) // reserved
}

/// IPv6 is an allowlist, not a denylist: only global unicast `2000::/3`,
/// minus the ranges inside it that embed or translate an IPv4 address or are
/// not servers. A denylist missed NAT64 `64:ff9b::/96` the first time round,
/// which on a DNS64 network reaches RFC 1918 hosts — so everything outside
/// `2000::/3` (NAT64, IPv4-compatible and -translated forms, discard `100::/64`,
/// ULA, link-local, multicast, loopback) is refused by construction.
///
/// | refused inside `2000::/3` | why |
/// |---|---|
/// | `2001::/32` Teredo | tunnels to an embedded IPv4 address |
/// | `2001:2::/48` | benchmarking |
/// | `2001:10::/28`, `2001:20::/28` | ORCHID identifiers, not addresses |
/// | `2001:db8::/32` | documentation |
/// | `2002::/16` 6to4 | tunnels to an embedded IPv4 address |
fn is_public_v6(v6: Ipv6Addr) -> bool {
    let s = v6.segments();
    let global_unicast = (s[0] & 0xe000) == 0x2000;
    global_unicast
        && !(s[0] == 0x2001 && s[1] == 0x0000)            // Teredo
        && !(s[0] == 0x2001 && s[1] == 0x0002 && s[2] == 0) // benchmarking
        && !(s[0] == 0x2001 && (s[1] & 0xfff0) == 0x0010)  // ORCHID
        && !(s[0] == 0x2001 && (s[1] & 0xfff0) == 0x0020)  // ORCHIDv2
        && !(s[0] == 0x2001 && s[1] == 0x0db8)            // documentation
        && s[0] != 0x2002 // 6to4
}

/// Resolves a host name. A trait so tests never touch DNS.
pub trait Resolver: Send + Sync {
    /// Every address `host` resolves to on `port`.
    fn resolve(&self, host: &str, port: u16) -> std::io::Result<Vec<SocketAddr>>;
}

/// The operating system's resolver.
///
/// An empty name is refused here, before the operating system sees it,
/// because what the system makes of one differs: glibc and macOS fail,
/// but Windows' `getaddrinfo` answers with the machine's own addresses.
/// An authorized target names a declared host, never an empty one, so this
/// only keeps the resolver's answer the same on every platform.
pub struct SystemResolver;

impl Resolver for SystemResolver {
    fn resolve(&self, host: &str, port: u16) -> std::io::Result<Vec<SocketAddr>> {
        if host.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "an empty host name",
            ));
        }
        Ok((host, port).to_socket_addrs()?.collect())
    }
}

/// Resolve and require that **every** answer is public, then pick the first.
///
/// "Every", not "any": a name that answers with one public and one private
/// address would otherwise depend on which one a later step happened to pick.
fn checked_address(resolver: &dyn Resolver, target: &Target) -> Result<SocketAddr, FetchError> {
    let addresses = resolver
        .resolve(&target.host, target.port)
        .map_err(|_| FetchError::Network)?;
    let first = *addresses.first().ok_or(FetchError::AddressRefused)?;
    if addresses.iter().all(|address| is_public(address.ip())) {
        Ok(first)
    } else {
        Err(FetchError::AddressRefused)
    }
}

// ── Credentials (V-S1..S3) ───────────────────────────────────────────────────

/// Redeems a lease into secret bytes.
///
/// Implemented by the daemon over the vault runtime, which knows two things
/// this crate never sees, and must refuse **without consuming the lease**
/// unless both hold:
///
/// - **V-S3** the lease was issued to the calling host;
/// - **V-S7** the secret is allowed to be sent to `destination` (`host:port`).
///
/// V-S7 exists because a manifest can name several hosts: without it, a key
/// minted for one API could be written into a request to another the same
/// agent may reach, where it could be logged or reflected in a form the
/// response mask does not recognize.
pub trait CredentialSource {
    /// Atomically consume `vault_ref` for a request to `destination`.
    fn redeem(&self, vault_ref: &str, destination: &str) -> Result<Zeroizing<Vec<u8>>, FetchError>;
}

/// The header value a secret becomes: `scheme + " " + secret`, or the secret.
fn credential_value(
    spec: &CredentialSpec,
    secret: &[u8],
) -> Result<Zeroizing<Vec<u8>>, FetchError> {
    if secret.len() < MIN_SECRET_BYTES || secret.len() > MAX_SECRET_BYTES {
        return Err(FetchError::CredentialRefused);
    }
    // Printable ASCII only: anything else is either a header-smuggling
    // attempt (CR/LF) or not something an HTTP header can carry.
    if !secret.iter().all(|b| (0x21..=0x7e).contains(b)) {
        return Err(FetchError::CredentialRefused);
    }
    let prefix = spec.scheme.map(CredentialScheme::as_str);
    let length = prefix.map_or(0, |p| p.len() + 1) + secret.len();
    let mut value = Zeroizing::new(Vec::with_capacity(length));
    if let Some(prefix) = prefix {
        value.extend_from_slice(prefix.as_bytes());
        value.push(b' ');
    }
    value.extend_from_slice(secret);
    Ok(value)
}

// ── The wire (V-R4, V-S2, V-S5) ──────────────────────────────────────────────

/// Serialize the HTTP/1.1 request. Allocated once at its exact final size,
/// because when a credential is present this buffer holds the secret.
fn encode_request(
    request: &FetchRequest,
    target: &Target,
    credential: Option<(CredentialHeader, &[u8])>,
) -> Zeroizing<Vec<u8>> {
    let host_header = if target.port == DEFAULT_HTTPS_PORT {
        target.host.clone()
    } else {
        format!("{}:{}", target.host, target.port)
    };
    let body = request.body.as_deref().unwrap_or("");
    let has_user_agent = request.headers.iter().any(|(name, _)| name == "user-agent");

    let mut lines: Vec<(&str, &[u8])> = vec![("host", host_header.as_bytes())];
    for (name, value) in &request.headers {
        lines.push((name, value.as_bytes()));
    }
    if !has_user_agent {
        lines.push(("user-agent", DEFAULT_USER_AGENT.as_bytes()));
    }
    lines.push(("accept-encoding", b"identity"));
    lines.push(("connection", b"close"));
    let content_length = body.len().to_string();
    if request.method == Method::Post {
        lines.push(("content-length", content_length.as_bytes()));
    }
    if let Some((header, value)) = credential {
        lines.push((header.as_str(), value));
    }

    let start = format!(
        "{} {} HTTP/1.1\r\n",
        request.method.as_str(),
        target.path_and_query
    );
    let size = start.len()
        + lines
            .iter()
            .map(|(name, value)| name.len() + 2 + value.len() + 2)
            .sum::<usize>()
        + 2
        + body.len();
    let mut out = Zeroizing::new(Vec::with_capacity(size));
    out.extend_from_slice(start.as_bytes());
    for (name, value) in lines {
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(b": ");
        out.extend_from_slice(value);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b"\r\n");
    out.extend_from_slice(body.as_bytes());
    debug_assert_eq!(out.len(), size);
    out
}

// ── Time (V-R5) ──────────────────────────────────────────────────────────────

/// A clock that only moves forward, as time elapsed since some fixed origin.
///
/// The pipeline never reads the time itself (CLAUDE.md rules 16 and 17): it is
/// handed one of these. This crate ships no implementation: reading the time
/// is an authority the application holds and passes in. The daemon adapts its
/// monotonic process clock; a test hands in a clock it can move by hand, and
/// "45 seconds later" costs nothing.
pub trait MonotonicClock: Send + Sync {
    /// Time elapsed since this clock's origin.
    fn now(&self) -> Duration;
}

/// The moment by which one fetch must be over.
///
/// A socket timeout bounds one wait: a server sending a byte every 14 s never
/// trips a 15 s read timeout. A deadline bounds their sum.
///
/// ```text
///   start                                             expires_at
///     │ connect │ handshake │ write │ read read read …    │
///     └────────── each wait gets min(per-op, time left) ──┘
/// ```
#[derive(Clone)]
pub struct Deadline {
    clock: Arc<dyn MonotonicClock>,
    expires_at: Duration,
}

impl Deadline {
    /// A deadline `total` from the clock's present.
    pub fn after(clock: Arc<dyn MonotonicClock>, total: Duration) -> Self {
        let expires_at = clock.now().saturating_add(total);
        Self { clock, expires_at }
    }

    /// Time left, or [`FetchError::Timeout`] when there is none. Never zero,
    /// which `std` rejects as a socket timeout.
    pub fn remaining(&self) -> Result<Duration, FetchError> {
        match self.expires_at.checked_sub(self.clock.now()) {
            Some(left) if !left.is_zero() => Ok(left),
            _ => Err(FetchError::Timeout),
        }
    }

    /// The timeout for the next blocking step: its own limit, or what is left
    /// of the fetch, whichever is shorter.
    pub fn clamp(&self, per_operation: Duration) -> Result<Duration, FetchError> {
        Ok(self.remaining()?.min(per_operation))
    }
}

/// Bounds and timeouts the transport must apply (V-R5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Connect timeout.
    pub connect_timeout: Duration,
    /// TLS handshake timeout.
    pub handshake_timeout: Duration,
    /// Per-read and per-write timeout.
    pub io_timeout: Duration,
    /// Longest the whole fetch may take; see [`Deadline`].
    pub total_timeout: Duration,
    /// Most bytes to read from the wire.
    pub max_wire_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(10),
            handshake_timeout: Duration::from_secs(10),
            io_timeout: Duration::from_secs(15),
            total_timeout: Duration::from_secs(u64::from(NET_FETCH_TIMEOUT_SECONDS)),
            max_wire_bytes: MAX_WIRE_BYTES,
        }
    }
}

/// Moves bytes. A trait so the policy above it is tested without sockets.
pub trait Transport: Send + Sync {
    /// Send `request` over TLS to `address`, using `server_name` for SNI and
    /// certificate verification, and read the response up to
    /// `limits.max_wire_bytes`.
    ///
    /// Every blocking step must be bounded by `deadline` as well as by the
    /// per-operation `limits`, and fail with [`FetchError::Timeout`] once it
    /// has passed.
    fn exchange(
        &self,
        server_name: &str,
        address: SocketAddr,
        request: &[u8],
        limits: &Limits,
        deadline: &Deadline,
    ) -> Result<Zeroizing<Vec<u8>>, FetchError>;
}

/// A TCP stream whose every read and write is bounded by a [`Deadline`].
///
/// The TLS layer sits *on top* of this, so the handshake, the request and the
/// response all pass through these two methods. That matters because one TLS
/// call can make any number of socket calls: a record arriving a byte at a
/// time is thousands of successful reads inside a single `read`. Checking
/// between TLS calls would never get a turn; checking between socket calls
/// does.
///
/// ```text
///   rustls  ── read ──▶ DeadlineStream ── set timeout = min(per-op, left) ──▶ socket
///                              └── nothing left ──▶ TimedOut
/// ```
struct DeadlineStream {
    tcp: TcpStream,
    per_operation: Duration,
    deadline: Deadline,
}

impl DeadlineStream {
    /// The timeout for the next socket call, or the error that ends the fetch.
    fn next_timeout(&self) -> std::io::Result<Option<Duration>> {
        self.deadline
            .clamp(self.per_operation)
            .map(Some)
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::TimedOut))
    }
}

impl Read for DeadlineStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.tcp.set_read_timeout(self.next_timeout()?)?;
        self.tcp.read(buf)
    }
}

impl Write for DeadlineStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.tcp.set_write_timeout(self.next_timeout()?)?;
        self.tcp.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.tcp.flush()
    }
}

/// The production transport: `tls-platform` over the checked address.
pub struct TlsTransport;

impl Transport for TlsTransport {
    fn exchange(
        &self,
        server_name: &str,
        address: SocketAddr,
        request: &[u8],
        limits: &Limits,
        deadline: &Deadline,
    ) -> Result<Zeroizing<Vec<u8>>, FetchError> {
        // A failure after the deadline is reported as the deadline: the layer
        // that noticed may describe a cut-off socket as something else.
        tls_exchange(server_name, address, request, limits, deadline)
            .map_err(|error| deadline.remaining().err().unwrap_or(error))
    }
}

fn tls_exchange(
    server_name: &str,
    address: SocketAddr,
    request: &[u8],
    limits: &Limits,
    deadline: &Deadline,
) -> Result<Zeroizing<Vec<u8>>, FetchError> {
    let endpoint =
        tls_platform::TlsEndpoint::new(server_name, address.port()).map_err(map_tls_error)?;
    let config = tls_platform::TlsConfig::https_default();

    let tcp = TcpStream::connect_timeout(&address, deadline.clamp(limits.connect_timeout)?)
        .map_err(map_io_error)?;
    let stream = DeadlineStream {
        tcp,
        per_operation: limits.handshake_timeout,
        deadline: deadline.clone(),
    };
    // `endpoint` carries the URL's host for SNI and certificate verification,
    // while the socket above is already connected to the checked address.
    let mut tls = tls_platform::RustlsConnector
        .handshake_over(endpoint, stream, &config)
        .map_err(map_tls_error)?;
    tls.get_mut().per_operation = limits.io_timeout;
    tls.write_all(request).map_err(map_io_error)?;
    tls.flush().map_err(map_io_error)?;
    read_limited(&mut tls, limits.max_wire_bytes)
}

/// Read until EOF or `limit` bytes, into one allocation made up front. A
/// response can echo the secret, so it gets the same care as the request.
pub fn read_limited(
    reader: &mut impl Read,
    limit: usize,
) -> Result<Zeroizing<Vec<u8>>, FetchError> {
    let mut buffer = Zeroizing::new(vec![0_u8; limit]);
    let mut filled = 0;
    while filled < limit {
        match reader.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            // A TLS peer that closes without close_notify after a complete
            // response is common; what we have is decoded and judged below.
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(error) => return Err(map_io_error(error)),
        }
    }
    buffer.truncate(filled);
    Ok(buffer)
}

fn map_io_error(error: std::io::Error) -> FetchError {
    match error.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => FetchError::Timeout,
        _ => FetchError::Network,
    }
}

fn map_tls_error(error: tls_platform::TlsError) -> FetchError {
    use tls_platform::TlsError;
    match error {
        TlsError::TcpConnect { source, .. } => map_io_error(source),
        TlsError::Timeout { .. } => FetchError::Timeout,
        TlsError::DnsResolutionFailed { .. } => FetchError::Network,
        _ => FetchError::Tls,
    }
}

// ── The response (V-R5..R7, V-S4) ────────────────────────────────────────────

/// What the model gets back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchResponse {
    /// HTTP status.
    pub status: u16,
    /// Allowlisted response headers, lowercased names.
    pub headers: Vec<(String, String)>,
    /// The UTF-8 body, with every echo of a secret masked.
    pub body: String,
    /// Whether the body was cut at [`MAX_RESPONSE_BODY_BYTES`].
    pub truncated: bool,
}

impl FetchResponse {
    /// The tool output object.
    pub fn to_json(&self) -> JsonValue {
        JsonValue::Object(vec![
            (
                "status".to_string(),
                JsonValue::Number(JsonNumber::Integer(i64::from(self.status))),
            ),
            (
                "headers".to_string(),
                JsonValue::Object(
                    self.headers
                        .iter()
                        .map(|(name, value)| (name.clone(), JsonValue::String(value.clone())))
                        .collect(),
                ),
            ),
            ("body".to_string(), JsonValue::String(self.body.clone())),
            ("truncated".to_string(), JsonValue::Bool(self.truncated)),
        ])
    }
}

/// Decode a raw response into a [`FetchResponse`].
///
/// `needles` are the injected header value and the secret, or empty for an
/// unauthenticated call. When present, `raw` has already been masked (which
/// covers the headers and the parser's copies of them), and the body is
/// masked **again after decoding**: chunked framing can sit in the middle of
/// an echo (`Bear\r\n9\r\nr tok…`), so no raw-byte pass can see it, and only
/// the reassembled body shows the whole secret.
///
/// `hit_wire_limit` says the transport stopped at its byte cap, so a body
/// that ends early is *truncated*, not malformed.
fn decode_response(
    raw: &[u8],
    hit_wire_limit: bool,
    needles: &[&[u8]],
) -> Result<FetchResponse, FetchError> {
    let head_end = find(raw, b"\r\n\r\n").ok_or(FetchError::Protocol)? + 4;
    if head_end > MAX_RESPONSE_HEAD_BYTES {
        return Err(FetchError::Protocol);
    }
    let parsed = http1::parse_response_head(&raw[..head_end]).map_err(|_| FetchError::Protocol)?;
    let body_bytes = &raw[parsed.body_offset.min(raw.len())..];

    // The decoded body may hold a reassembled secret until it is masked, so
    // it is zeroizing and allocated once at its final capacity.
    let owned = |bytes: &[u8]| {
        let mut body = Zeroizing::new(Vec::with_capacity(bytes.len()));
        body.extend_from_slice(bytes);
        body
    };
    let (mut body, mut truncated) = match parsed.body_kind {
        BodyKind::None => (Zeroizing::new(Vec::new()), false),
        BodyKind::ContentLength(length) => {
            if body_bytes.len() >= length {
                (owned(&body_bytes[..length]), false)
            } else if hit_wire_limit {
                (owned(body_bytes), true)
            } else {
                return Err(FetchError::Protocol);
            }
        }
        BodyKind::UntilEof => (owned(body_bytes), hit_wire_limit),
        BodyKind::Chunked => decode_chunked(body_bytes, hit_wire_limit)?,
    };

    if !needles.is_empty() {
        mask_echoes(&mut body, needles);
    }
    if body.len() > MAX_RESPONSE_BODY_BYTES {
        body.truncate(MAX_RESPONSE_BODY_BYTES);
        truncated = true;
    }
    if truncated && !needles.is_empty() {
        // An echo cut off at the end is only a *partial* match, which the
        // matcher cannot see. Masking a tail only when it looks like a prefix
        // of the secret would be an oracle: whether it got masked would tell
        // the model whether its guess was right, one byte at a time. So the
        // tail is dropped unconditionally, by a fixed length that depends on
        // neither the content nor the secret.
        // The longest possible needle (scheme word, space, maximum secret),
        // not the actual one: a tail sized by the real secret would let a
        // model that knows the full response length work out the secret's
        // length.
        let tail = (MAX_SECRET_BYTES + "Bearer ".len()) * MAX_ENCODED_BYTE_LEN - 1;
        let keep = body.len().saturating_sub(tail);
        body.truncate(keep);
    }
    let body = utf8_body(body.to_vec(), truncated)?;

    let mut headers: Vec<(String, String)> = Vec::new();
    for header in &parsed.head.headers {
        let name = header.name.to_ascii_lowercase();
        // V-R5a: only values that are short and free of control characters, and of
        // those the first acceptable occurrence of each name, so the headers'
        // encoded size is bounded and the body budget can never be starved.
        if ALLOWED_RESPONSE_HEADERS.contains(&name.as_str())
            && !headers.iter().any(|(kept, _)| *kept == name)
            && header.value.len() <= MAX_RESPONSE_HEADER_VALUE_BYTES
            && !header
                .value
                .chars()
                .any(|c| (c.is_control() && c != '\t') || c == '\u{7f}')
        {
            headers.push((name, header.value.clone()));
        }
    }
    // V-R5a: cut the body so the encoded output fits the tool-result codec.
    let (body, cut) = fit_body(body, body_budget(&headers));
    let truncated = truncated || cut;
    Ok(FetchResponse {
        status: parsed.head.status,
        headers,
        body,
        truncated,
    })
}

/// The bytes `c` occupies inside a JSON string once encoded the way the host
/// data-plane codec (`serde_json`) encodes it.
///
/// `"` and `\` and the control characters with a short escape (`\b \f \n \r
/// \t`) take two bytes; every other control character takes the six of
/// `\u00XX`; everything else, including U+007F and all non-ASCII, is written
/// as its UTF-8 bytes. A test checks this against `serde_json` itself.
pub fn escaped_len(c: char) -> usize {
    match c {
        '"' | '\\' | '\u{8}' | '\u{c}' | '\n' | '\r' | '\t' => 2,
        c if (c as u32) < 0x20 => 6,
        c => c.len_utf8(),
    }
}

fn escaped_str_len(text: &str) -> usize {
    text.chars().map(escaped_len).sum()
}

/// How many escaped bytes the body may take, given the headers that will
/// accompany it (D18V V-R5a):
///
/// ```text
/// body_budget = MODEL_TOOL_RESULT_JSON_BYTES
///             - RESULT_ENVELOPE_RESERVE_BYTES
///             - encoded_len(headers)
/// ```
///
/// where `encoded_len(headers)` is the size of the headers object:
/// `{` + `"name":"value"` entries joined by `,` + `}`.
pub fn body_budget(headers: &[(String, String)]) -> usize {
    let entries: usize = headers
        .iter()
        .map(|(name, value)| escaped_str_len(name) + escaped_str_len(value) + 5)
        .sum();
    let separators = headers.len().saturating_sub(1);
    let encoded_headers = 2 + entries + separators;
    MODEL_TOOL_RESULT_JSON_BYTES
        .saturating_sub(RESULT_ENVELOPE_RESERVE_BYTES)
        .saturating_sub(encoded_headers)
}

/// The longest prefix of `body`, ending on a character boundary, whose
/// escaped length is at most `budget`. Returns whether anything was cut.
fn fit_body(body: String, budget: usize) -> (String, bool) {
    let mut used = 0usize;
    for (index, c) in body.char_indices() {
        used += escaped_len(c);
        if used > budget {
            let mut body = body;
            body.truncate(index);
            return (body, true);
        }
    }
    (body, false)
}

/// Longest accepted chunk-size line (hex digits plus any extensions).
const MAX_CHUNK_LINE_BYTES: usize = 128;

/// Chunked transfer decoding. Returns `(body, truncated)`.
///
/// The chunk size is the server's word, and the server is not trusted: a
/// size near `usize::MAX` makes `size + 2` wrap, and a naive slice then
/// panics the daemon. So every size is checked against what could possibly
/// fit — the bytes actually present and the remaining body budget — with
/// checked arithmetic, before any slice is taken.
fn decode_chunked(
    mut input: &[u8],
    hit_wire_limit: bool,
) -> Result<(Zeroizing<Vec<u8>>, bool), FetchError> {
    let mut body = Zeroizing::new(Vec::with_capacity(MAX_RESPONSE_BODY_BYTES.min(input.len())));
    loop {
        let Some(line_end) = find(input, b"\r\n") else {
            if input.len() > MAX_CHUNK_LINE_BYTES {
                return Err(FetchError::Protocol);
            }
            return incomplete(body, hit_wire_limit);
        };
        if line_end > MAX_CHUNK_LINE_BYTES {
            return Err(FetchError::Protocol);
        }
        let size_text =
            std::str::from_utf8(&input[..line_end]).map_err(|_| FetchError::Protocol)?;
        let size_text = size_text.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_text, 16).map_err(|_| FetchError::Protocol)?;
        input = &input[line_end + 2..];
        if size == 0 {
            return Ok((body, false));
        }
        let remaining_budget = MAX_RESPONSE_BODY_BYTES.saturating_sub(body.len());
        let framed = size.checked_add(2).ok_or(FetchError::Protocol)?;
        if input.len() < framed {
            // Not all here: either the stream was cut at the wire limit, or
            // the server lied about the size.
            body.extend_from_slice(&input[..size.min(input.len()).min(remaining_budget)]);
            return incomplete(body, hit_wire_limit);
        }
        if &input[size..framed] != b"\r\n" {
            return Err(FetchError::Protocol);
        }
        if size > remaining_budget {
            body.extend_from_slice(&input[..remaining_budget]);
            return Ok((body, true));
        }
        body.extend_from_slice(&input[..size]);
        input = &input[framed..];
    }
}

fn incomplete(
    body: Zeroizing<Vec<u8>>,
    hit_wire_limit: bool,
) -> Result<(Zeroizing<Vec<u8>>, bool), FetchError> {
    if hit_wire_limit {
        Ok((body, true))
    } else {
        Err(FetchError::Protocol)
    }
}

/// V-R7: text only. A truncated body may end mid-character; that tail is
/// dropped rather than reported as binary.
fn utf8_body(body: Vec<u8>, truncated: bool) -> Result<String, FetchError> {
    match String::from_utf8(body) {
        Ok(text) => Ok(text),
        Err(error) => {
            let utf8 = error.utf8_error();
            if truncated && utf8.error_len().is_none() {
                let valid = utf8.valid_up_to();
                let mut bytes = error.into_bytes();
                bytes.truncate(valid);
                Ok(String::from_utf8(bytes).expect("valid_up_to marks a UTF-8 prefix"))
            } else {
                Err(FetchError::BinaryBody)
            }
        }
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// The most bytes one needle byte can occupy in a response: `\u00XX`.
const MAX_ENCODED_BYTE_LEN: usize = 6;

/// V-S4: overwrite every echo of every needle with `*`, in place.
///
/// Run twice: on the raw zeroizing wire buffer before anything parses or
/// copies it (headers, and the parser's copies of them, are then clean), and
/// on the decoded body (where a chunk boundary inside an echo has been
/// joined back together). Each matched byte becomes `*`, so lengths never
/// change and `Content-Length` and chunk sizes still frame the body.
///
/// An echo is found in whatever mix of encodings it was reflected in: each
/// byte of the needle may appear as itself, as `%XX` in either hex case, as a
/// JSON `\u00XX` escape, as a backslash escape of `"` `\\` `/`, or (for the
/// space in `Bearer <secret>`) as a form-encoding `+`. Matching byte by byte
/// covers Python's `quote` keeping `/`, Go's `\u003c`, PHP's `\/`, and
/// lowercase escapes, without enumerating every combination as a variant --
/// and so without ever materializing an encoded copy of the secret.
fn mask_echoes(buffer: &mut [u8], needles: &[&[u8]]) {
    for needle in needles {
        if needle.len() < MIN_SECRET_BYTES {
            continue;
        }
        let mut position = 0;
        while position < buffer.len() {
            match match_echo(buffer, position, needle) {
                Some(end) => {
                    buffer[position..end].fill(b'*');
                    position = end;
                }
                None => position += 1,
            }
        }
    }
}

/// If `needle` is echoed at `start`, in any per-byte encoding, where it ends.
///
/// Tracks every live haystack offset rather than committing to the first
/// encoding that fits. Committing is wrong when the secret itself contains an
/// encoding introducer: for a secret holding `%25`, the plain echo `%25` and
/// the encoded `%` start the same way, and a greedy matcher that takes `%25`
/// as one encoded byte falls out of step and misses the echo entirely. The
/// live set stays tiny — each needle byte advances an offset by 1, 2, 3 or 6
/// — and is capped, so the scan stays linear.
fn match_echo(haystack: &[u8], start: usize, needle: &[u8]) -> Option<usize> {
    const MAX_LIVE_OFFSETS: usize = 16;
    let mut live: Vec<usize> = vec![start];
    for &byte in needle {
        let mut next: Vec<usize> = Vec::with_capacity(live.len() * 2);
        for &at in &live {
            for length in encodings_of_byte_at(haystack, at, byte) {
                let end = at + length;
                if !next.contains(&end) && next.len() < MAX_LIVE_OFFSETS {
                    next.push(end);
                }
            }
        }
        if next.is_empty() {
            return None;
        }
        live = next;
    }
    // Mask as much as any reading of the echo covers.
    live.into_iter().max()
}

/// Every length at `at` that encodes `byte`: plain, and each escape form.
fn encodings_of_byte_at(haystack: &[u8], at: usize, byte: u8) -> impl Iterator<Item = usize> {
    let encoded = encoded_byte_at(haystack, at, byte);
    let plain = (haystack.get(at) == Some(&byte)).then_some(1);
    encoded
        .into_iter()
        .chain(plain.filter(|_| encoded != Some(1)))
}

/// How many bytes at `at` encode `byte`, if any.
fn encoded_byte_at(haystack: &[u8], at: usize, byte: u8) -> Option<usize> {
    let rest = haystack.get(at..)?;
    let first = *rest.first()?;
    if first == b'%' && rest.len() >= 3 && hex_pair(rest[1], rest[2]) == Some(byte) {
        return Some(3);
    }
    if first == b'\\' {
        if rest.len() >= 6
            && matches!(rest[1], b'u' | b'U')
            && rest[2] == b'0'
            && rest[3] == b'0'
            && hex_pair(rest[4], rest[5]) == Some(byte)
        {
            return Some(6);
        }
        if rest.len() >= 2 && rest[1] == byte && matches!(byte, b'"' | b'\\' | b'/') {
            return Some(2);
        }
    }
    if byte == b' ' && first == b'+' {
        return Some(1);
    }
    (first == byte).then_some(1)
}

fn hex_pair(high: u8, low: u8) -> Option<u8> {
    let digit = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    Some(digit(high)? << 4 | digit(low)?)
}

// ── The operation ────────────────────────────────────────────────────────────

/// `net.fetch`, parameterized by how names resolve and how bytes move.
pub struct NetFetch<R: Resolver, T: Transport> {
    resolver: R,
    transport: T,
    limits: Limits,
    clock: Arc<dyn MonotonicClock>,
}

impl NetFetch<SystemResolver, TlsTransport> {
    /// The production composition: system DNS and `tls-platform`, timed by
    /// the application's `clock`.
    pub fn production(clock: Arc<dyn MonotonicClock>) -> Self {
        Self::new(SystemResolver, TlsTransport, clock)
    }
}

impl<R: Resolver, T: Transport> NetFetch<R, T> {
    /// Compose a fetcher with the default [`Limits`].
    pub fn new(resolver: R, transport: T, clock: Arc<dyn MonotonicClock>) -> Self {
        Self {
            resolver,
            transport,
            limits: Limits::default(),
            clock,
        }
    }

    /// Run one fetch for a host whose signed manifest produced `allowlist`.
    ///
    /// `credentials` is consulted only when the request carries a
    /// credential, and only after every refusal that does not need the
    /// network has had its chance (V-S6).
    pub fn execute(
        &self,
        allowlist: &NetAllowlist,
        request: &FetchRequest,
        credentials: Option<&dyn CredentialSource>,
    ) -> Result<FetchResponse, FetchError> {
        self.execute_within(allowlist, request, credentials, None)
    }

    /// [`NetFetch::execute`] for a caller that has its own deadline: the
    /// fetch gets the shorter of `within` and [`Limits::total_timeout`]. A
    /// caller can only tighten the limit, never extend it.
    pub fn execute_within(
        &self,
        allowlist: &NetAllowlist,
        request: &FetchRequest,
        credentials: Option<&dyn CredentialSource>,
        within: Option<Duration>,
    ) -> Result<FetchResponse, FetchError> {
        // V-R5: one deadline for the whole fetch, fixed before any work.
        let total = within.map_or(self.limits.total_timeout, |within| {
            within.min(self.limits.total_timeout)
        });
        let deadline = Deadline::after(Arc::clone(&self.clock), total);
        let target = allowlist.authorize(&request.url)?;
        let address = checked_address(&self.resolver, &target)?;
        // The system resolver cannot be interrupted, but its time counts. A
        // fetch that is already over must not spend a lease (V-S6).
        deadline.remaining()?;

        let redeemed = match &request.credential {
            None => None,
            Some(spec) => {
                let source = credentials.ok_or(FetchError::CredentialRefused)?;
                let destination = format!("{}:{}", target.host, target.port);
                let secret = source.redeem(&spec.vault_ref, &destination)?;
                let value = credential_value(spec, &secret)?;
                Some((spec.header, secret, value))
            }
        };

        let wire = encode_request(
            request,
            &target,
            redeemed
                .as_ref()
                .map(|(header, _, value)| (*header, value.as_slice())),
        );
        let mut raw =
            self.transport
                .exchange(&target.host, address, &wire, &self.limits, &deadline)?;
        drop(wire);
        let stream_was_cut = raw.len() >= self.limits.max_wire_bytes;
        let needles: Vec<&[u8]> = match &redeemed {
            Some((_, secret, value)) => vec![value.as_slice(), secret.as_slice()],
            None => Vec::new(),
        };
        mask_echoes(&mut raw, &needles);
        decode_response(&raw, stream_was_cut, &needles)
    }
}

/// One `net.fetch` execution, behind an object-safe face.
///
/// [`NetFetch`] is generic over its resolver and transport, which is right for
/// the operation and awkward for a consumer that holds one in a long-lived
/// composition: every type that stores it would inherit the two parameters.
/// The daemon holds `Arc<dyn Fetcher>` instead. Production passes
/// [`NetFetch::production`], and an end-to-end test passes a `NetFetch` over a
/// fake resolver and transport, so authorization, address checks, credential
/// redemption and masking all still run for real. Only DNS and the TLS
/// transport are replaced.
///
/// **Sealed.** Only `NetFetch` implements it. A `Fetcher` is handed the
/// daemon's lease redeemer, so an implementation that skipped
/// [`NetAllowlist::authorize`] or the public-address check would be a way to
/// spend a credential anywhere. Sealing makes "every fetcher is the real
/// pipeline" a property of the types (D18V V-D5a), not a convention. A test
/// that wants a different network passes a [`Resolver`] and a [`Transport`]
/// to [`NetFetch::new`] instead.
pub trait Fetcher: Send + Sync + sealed::Sealed {
    /// See [`NetFetch::execute_within`].
    fn fetch(
        &self,
        allowlist: &NetAllowlist,
        request: &FetchRequest,
        credentials: Option<&dyn CredentialSource>,
        within: Option<Duration>,
    ) -> Result<FetchResponse, FetchError>;
}

mod sealed {
    /// The private supertrait that seals [`super::Fetcher`].
    pub trait Sealed {}

    impl<R: super::Resolver, T: super::Transport> Sealed for super::NetFetch<R, T> {}
}

impl<R: Resolver, T: Transport> Fetcher for NetFetch<R, T> {
    fn fetch(
        &self,
        allowlist: &NetAllowlist,
        request: &FetchRequest,
        credentials: Option<&dyn CredentialSource>,
        within: Option<Duration>,
    ) -> Result<FetchResponse, FetchError> {
        self.execute_within(allowlist, request, credentials, within)
    }
}

// ── The D18D definition ──────────────────────────────────────────────────────

/// The `net.fetch` tool definition.
///
/// The `headers` schemas enumerate their allowlists as the only properties,
/// with unknown fields refused, so the schema a model sees *is* the rule.
pub fn tool_definition() -> ToolDefinition {
    let string_headers = |names: &[&str]| JsonSchema::Object {
        properties: names
            .iter()
            .map(|name| SchemaProperty::new(*name, JsonSchema::String))
            .collect(),
        required: vec![],
        allow_unknown_fields: false,
    };
    let enum_of = |values: &[&str]| JsonSchema::Enum {
        values: values
            .iter()
            .map(|value| JsonValue::String((*value).to_string()))
            .collect(),
    };
    ToolDefinition {
        tool_id: NET_FETCH_TOOL_ID.to_string(),
        display_name: "Fetch a URL".to_string(),
        description: "Fetch an HTTPS URL that this agent's signed manifest declares. To \
                      authenticate, first call vault.request_lease and pass its vault_ref as \
                      credential.vault_ref; the secret never reaches you."
            .to_string(),
        input_schema: JsonSchema::Object {
            properties: vec![
                SchemaProperty::new("url", JsonSchema::String),
                SchemaProperty::new("method", enum_of(&["GET", "POST"])),
                SchemaProperty::new("headers", string_headers(ALLOWED_REQUEST_HEADERS)),
                SchemaProperty::new("body", JsonSchema::String),
                SchemaProperty::new(
                    "credential",
                    JsonSchema::Object {
                        properties: vec![
                            SchemaProperty::new("vault_ref", JsonSchema::String),
                            SchemaProperty::new(
                                "header",
                                enum_of(&["authorization", "x-api-key", "x-auth-token"]),
                            ),
                            SchemaProperty::new("scheme", enum_of(&["Bearer", "Basic", "Token"])),
                        ],
                        required: vec!["vault_ref".to_string(), "header".to_string()],
                        allow_unknown_fields: false,
                    },
                ),
            ],
            required: vec!["url".to_string(), "method".to_string()],
            allow_unknown_fields: false,
        },
        output_schema: Some(JsonSchema::Object {
            properties: vec![
                SchemaProperty::new("status", JsonSchema::Integer),
                SchemaProperty::new("headers", string_headers(ALLOWED_RESPONSE_HEADERS)),
                SchemaProperty::new("body", JsonSchema::String),
                SchemaProperty::new("truncated", JsonSchema::Boolean),
            ],
            required: vec![
                "status".to_string(),
                "headers".to_string(),
                "body".to_string(),
                "truncated".to_string(),
            ],
            allow_unknown_fields: false,
        }),
        side_effects: ToolSideEffects::External,
        idempotency: ToolIdempotency::Never,
        concurrency: ToolConcurrency::Safe,
        streaming: ToolStreaming::None,
        // Declared, not enforced on the daemon model-tool path today (D18V
        // "Privilege").
        required_tier: PrivilegeTier::Tier1,
        required_capabilities: vec!["net:connect".to_string()],
        preferred_lock_scope: None,
        timeout_seconds: Some(NET_FETCH_TIMEOUT_SECONDS),
        tags: vec!["net".to_string(), "vault".to_string()],
        stability: ToolStability::Experimental,
    }
}

#[cfg(test)]
mod unit {
    use super::*;
    use std::net::TcpListener;
    use std::time::Instant;

    /// Real elapsed time, for tests that wait on real sockets.
    struct TestClock(Instant);

    impl MonotonicClock for TestClock {
        fn now(&self) -> Duration {
            self.0.elapsed()
        }
    }

    /// A plain-TCP stream to a loopback server, bounded by `total`. TLS sits
    /// above this wrapper, so what holds for it holds for the TLS reads.
    fn bounded_stream(
        total: Duration,
        serve: impl FnOnce(TcpStream) + Send + 'static,
    ) -> DeadlineStream {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((stream, _)) = listener.accept() {
                serve(stream);
            }
        });
        DeadlineStream {
            tcp: TcpStream::connect(address).unwrap(),
            per_operation: Duration::from_secs(15),
            deadline: Deadline::after(Arc::new(TestClock(Instant::now())), total),
        }
    }

    #[test]
    fn a_response_trickled_byte_by_byte_hits_the_total_deadline() {
        let mut stream = bounded_stream(Duration::from_millis(300), |mut server| {
            for _ in 0..40 {
                std::thread::sleep(Duration::from_millis(40));
                if server.write_all(b"x").is_err() {
                    return;
                }
            }
        });
        let started = Instant::now();
        let outcome = read_limited(&mut stream, 1024).map(|bytes| bytes.len());
        assert_eq!(outcome, Err(FetchError::Timeout));
        assert!(started.elapsed() < Duration::from_millis(900));
    }

    #[test]
    fn a_prompt_server_is_read_to_the_end() {
        let mut stream = bounded_stream(Duration::from_millis(1500), |mut server| {
            let mut request = [0_u8; 4];
            server.read_exact(&mut request).unwrap();
            server.write_all(b"pong").unwrap();
        });
        stream.write_all(b"ping").unwrap();
        stream.flush().unwrap();
        assert_eq!(&*read_limited(&mut stream, 1024).unwrap(), b"pong");
    }

    #[test]
    fn nothing_is_written_once_the_deadline_has_passed() {
        let mut stream = bounded_stream(Duration::from_millis(20), |server| {
            std::thread::sleep(Duration::from_millis(500));
            drop(server);
        });
        std::thread::sleep(Duration::from_millis(40));
        let error = stream.write_all(b"ping").map_err(map_io_error);
        assert_eq!(error, Err(FetchError::Timeout));
    }

    #[test]
    fn a_handshake_timeout_is_a_timeout_not_a_tls_failure() {
        assert_eq!(
            map_tls_error(tls_platform::TlsError::Timeout {
                phase: "tls-handshake",
                elapsed_ms: 1,
            }),
            FetchError::Timeout
        );
    }

    #[test]
    fn chunked_decoding_handles_extensions_and_detects_truncation() {
        let complete = b"4;ext=1\r\nwiki\r\n5\r\npedia\r\n0\r\n\r\n";
        let (body, truncated) = decode_chunked(complete, false).unwrap();
        assert_eq!((body.as_slice(), truncated), (&b"wikipedia"[..], false));
        let cut = b"4\r\nwiki\r\n5\r\npe";
        assert_eq!(decode_chunked(cut, false).err(), Some(FetchError::Protocol));
        let (body, truncated) = decode_chunked(cut, true).unwrap();
        assert_eq!((body.as_slice(), truncated), (&b"wikipe"[..], true));
        assert_eq!(
            decode_chunked(b"zz\r\n", false).err(),
            Some(FetchError::Protocol)
        );
        assert_eq!(
            decode_chunked(b"2\r\nabXX", false).err(),
            Some(FetchError::Protocol)
        );
        let (body, truncated) = decode_chunked(b"2", true).unwrap();
        assert_eq!((body.as_slice(), truncated), (&b""[..], true));
    }

    #[test]
    fn mask_echoes_masks_every_encoding_in_place() {
        let needles: [&[u8]; 1] = [b"tok/12\"34"];
        // Each echo, in some encoding, between angle brackets: the whole
        // inside must become `*`, and the brackets must survive.
        for echoed in [
            &br#"<tok/12"34>"#[..],
            br#"<tok\/12\"34>"#,
            b"<tok%2F12%2234>",
            b"<tok%2f12%2234>",
            br#"<tok\u002f12\u002234>"#,
            b"<tok/12%2234>",
        ] {
            let mut buffer = echoed.to_vec();
            mask_echoes(&mut buffer, &needles);
            let mut expected = vec![b'*'; echoed.len()];
            expected[0] = b'<';
            *expected.last_mut().unwrap() = b'>';
            assert_eq!(buffer, expected, "{}", String::from_utf8_lossy(echoed));
        }
        // A partial echo is ordinary text and is left alone.
        let mut partial = br#"<tok/12"3>"#.to_vec();
        mask_echoes(&mut partial, &needles);
        assert_eq!(&partial, br#"<tok/12"3>"#);
        let spaced: [&[u8]; 1] = [b"Bearer abcdefgh"];
        let mut form = b"x=Bearer+abcdefgh".to_vec();
        mask_echoes(&mut form, &spaced);
        assert_eq!(&form, b"x=***************");
    }

    #[test]
    fn a_secret_containing_escape_introducers_is_masked_when_echoed_plainly() {
        // Greedy matching took "%25" as one encoded "%" and fell out of step;
        // the live-offset matcher tries both readings.
        for secret in [&b"ab%25cd\\\\ef"[..], b"x\\u0041yz123"] {
            let mut buffer = [b"<".as_slice(), secret, b">"].concat();
            mask_echoes(&mut buffer, &[secret]);
            let mut expected = vec![b'*'; buffer.len()];
            expected[0] = b'<';
            *expected.last_mut().unwrap() = b'>';
            assert_eq!(buffer, expected, "{}", String::from_utf8_lossy(secret));
        }
    }

    #[test]
    fn short_needles_are_never_masked() {
        let mut buffer = b"abc abc".to_vec();
        mask_echoes(&mut buffer, &[b"abc"]);
        assert_eq!(&buffer, b"abc abc");
    }

    #[test]
    fn hex_pairs_decode_both_cases_and_refuse_non_hex() {
        assert_eq!(hex_pair(b'2', b'F'), Some(0x2f));
        assert_eq!(hex_pair(b'2', b'f'), Some(0x2f));
        assert_eq!(hex_pair(b'g', b'0'), None);
    }

    #[test]
    fn utf8_body_keeps_a_truncated_prefix_but_refuses_binary() {
        let mut cut = "héllo".as_bytes().to_vec();
        cut.truncate(2); // splits the é
        assert_eq!(utf8_body(cut.clone(), true).unwrap(), "h");
        assert_eq!(utf8_body(cut, false), Err(FetchError::BinaryBody));
        assert_eq!(
            utf8_body(vec![0xff, b'a'], true),
            Err(FetchError::BinaryBody)
        );
    }

    #[test]
    fn credential_values_are_bounded_and_printable() {
        let spec = CredentialSpec {
            vault_ref: "r".into(),
            header: CredentialHeader::Authorization,
            scheme: Some(CredentialScheme::Bearer),
        };
        assert_eq!(
            &*credential_value(&spec, b"abcdefgh").unwrap(),
            b"Bearer abcdefgh"
        );
        for bad in [
            &b"short"[..],
            b"has space1",
            b"line\r\nbrk",
            &[b'a'; 4097][..],
        ] {
            assert_eq!(
                credential_value(&spec, bad).err(),
                Some(FetchError::CredentialRefused)
            );
        }
        let bare = CredentialSpec {
            scheme: None,
            ..spec
        };
        assert_eq!(&*credential_value(&bare, b"abcdefgh").unwrap(), b"abcdefgh");
    }

    #[test]
    fn io_and_tls_errors_map_to_bounded_kinds() {
        use std::io::{Error, ErrorKind};
        assert_eq!(
            map_io_error(Error::from(ErrorKind::TimedOut)),
            FetchError::Timeout
        );
        assert_eq!(
            map_io_error(Error::from(ErrorKind::WouldBlock)),
            FetchError::Timeout
        );
        assert_eq!(
            map_io_error(Error::from(ErrorKind::ConnectionReset)),
            FetchError::Network
        );
        assert_eq!(
            map_tls_error(tls_platform::TlsError::TcpConnect {
                host: "h".into(),
                port: 443,
                source: Error::from(ErrorKind::TimedOut),
            }),
            FetchError::Timeout
        );
        assert_eq!(
            map_tls_error(tls_platform::TlsError::DnsResolutionFailed {
                host: "h".into(),
                message: "m".into(),
            }),
            FetchError::Network
        );
        assert_eq!(
            map_tls_error(tls_platform::TlsError::InvalidPort { port: 0 }),
            FetchError::Tls
        );
    }
}
