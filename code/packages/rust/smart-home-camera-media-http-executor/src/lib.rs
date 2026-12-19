//! Pinned authenticated HTTP snapshot delivery for camera-media leases.

#![forbid(unsafe_code)]

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use coding_adventures_csprng::random_array;
use coding_adventures_zeroize::Zeroizing;
use http1::parse_response_head;
use http_core::{find_header, BodyKind, Header};
use http_digest_auth::{DigestAlgorithm, DigestChallenge};
use smart_home_camera_media::{
    CameraMediaCredentialRegistry, CameraMediaExecution, CameraMediaExecutionError,
    CameraMediaExecutionResult, CameraMediaExecutor, CameraMediaKind,
};
use smart_home_core::EntityId;
use std::collections::BTreeMap;
use std::fmt;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::time::Duration;
use tls_platform::{default_connector, TlsConfig, TlsConnector, VerifyMode};
use url_parser::Url;

pub const VERSION: &str = "0.1.0";
pub const DEFAULT_MAX_HEADER_BYTES: usize = 64 * 1024;
pub const DEFAULT_MAX_CREDENTIALS: usize = 128;
pub const DEFAULT_TIMEOUT_MS: u64 = 10_000;
pub const MAX_ENDPOINT_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraMediaHttpPolicy {
    pub timeout_ms: u64,
    pub max_header_bytes: usize,
    pub max_credentials: usize,
    /// Explicit fixture-only escape hatch. Production defaults remain HTTPS.
    pub allow_plaintext_loopback: bool,
}

impl Default for CameraMediaHttpPolicy {
    fn default() -> Self {
        Self {
            timeout_ms: DEFAULT_TIMEOUT_MS,
            max_header_bytes: DEFAULT_MAX_HEADER_BYTES,
            max_credentials: DEFAULT_MAX_CREDENTIALS,
            allow_plaintext_loopback: false,
        }
    }
}

pub struct CameraMediaHttpCredentials {
    username: Zeroizing<String>,
    password: Zeroizing<String>,
}

impl CameraMediaHttpCredentials {
    pub fn new(username: impl Into<String>, password: impl Into<String>) -> Result<Self, String> {
        let username = Zeroizing::new(username.into());
        let password = Zeroizing::new(password.into());
        if username.is_empty()
            || username.contains(':')
            || username.contains(['\r', '\n', '\0'])
            || password.contains(['\r', '\n', '\0'])
        {
            return Err("camera media credentials are empty or contain unsafe text".to_string());
        }
        Ok(Self { username, password })
    }
}

impl fmt::Debug for CameraMediaHttpCredentials {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CameraMediaHttpCredentials")
            .field("username", &"[REDACTED]")
            .field("password", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraMediaHttpCredentialError {
    CredentialQuotaExceeded { maximum: usize },
    CredentialAlreadyRegistered,
}

impl fmt::Display for CameraMediaHttpCredentialError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CredentialQuotaExceeded { maximum } => {
                write!(
                    formatter,
                    "camera media credential quota of {maximum} is exhausted"
                )
            }
            Self::CredentialAlreadyRegistered => {
                formatter.write_str("camera media credentials are already registered")
            }
        }
    }
}

pub struct CameraMediaHttpExecutor {
    connector: Box<dyn TlsConnector>,
    tls_config: TlsConfig,
    policy: CameraMediaHttpPolicy,
    credentials: BTreeMap<EntityId, CameraMediaHttpCredentials>,
}

impl fmt::Debug for CameraMediaHttpExecutor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CameraMediaHttpExecutor")
            .field("policy", &self.policy)
            .field("credential_count", &self.credentials.len())
            .field("credentials", &"[REDACTED]")
            .finish_non_exhaustive()
    }
}

impl Default for CameraMediaHttpExecutor {
    fn default() -> Self {
        Self::new(
            default_connector(),
            TlsConfig::https_default(),
            CameraMediaHttpPolicy::default(),
        )
    }
}

impl CameraMediaHttpExecutor {
    pub fn new(
        connector: Box<dyn TlsConnector>,
        mut tls_config: TlsConfig,
        mut policy: CameraMediaHttpPolicy,
    ) -> Self {
        tls_config.verify_mode = VerifyMode::Strict;
        tls_config.alpn_protocols = vec!["http/1.1".to_string()];
        policy.timeout_ms = policy.timeout_ms.max(1);
        policy.max_header_bytes = policy.max_header_bytes.max(1);
        policy.max_credentials = policy.max_credentials.max(1);
        Self {
            connector,
            tls_config,
            policy,
            credentials: BTreeMap::new(),
        }
    }

    pub fn register_credentials(
        &mut self,
        entity_id: EntityId,
        credentials: CameraMediaHttpCredentials,
    ) -> Result<(), CameraMediaHttpCredentialError> {
        if self.credentials.contains_key(&entity_id) {
            return Err(CameraMediaHttpCredentialError::CredentialAlreadyRegistered);
        }
        if self.credentials.len() >= self.policy.max_credentials {
            return Err(CameraMediaHttpCredentialError::CredentialQuotaExceeded {
                maximum: self.policy.max_credentials,
            });
        }
        self.credentials.insert(entity_id, credentials);
        Ok(())
    }

    pub fn unregister_credentials(&mut self, entity_id: &EntityId) -> bool {
        self.credentials.remove(entity_id).is_some()
    }

    pub fn credential_count(&self) -> usize {
        self.credentials.len()
    }

    fn fetch_snapshot(
        &self,
        execution: CameraMediaExecution<'_>,
    ) -> Result<Vec<u8>, CameraMediaExecutionError> {
        self.fetch_snapshot_parts(
            execution.entity_id(),
            execution.endpoint_uri(),
            execution.connection_target(),
            execution.max_snapshot_bytes(),
        )
    }

    fn fetch_snapshot_parts(
        &self,
        entity_id: &EntityId,
        endpoint_uri: &str,
        connection_target: Option<&smart_home_camera_media::CameraMediaConnectionTarget>,
        maximum_snapshot_bytes: usize,
    ) -> Result<Vec<u8>, CameraMediaExecutionError> {
        let endpoint = parse_endpoint(endpoint_uri, connection_target, &self.policy)?;
        let mut response = self.exchange(&endpoint, None, maximum_snapshot_bytes)?;
        if response.status == 401 {
            let credentials = self
                .credentials
                .get(entity_id)
                .ok_or(CameraMediaExecutionError::Rejected)?;
            let auth = select_auth(&response.headers)?;
            let auth_header = authorization(&auth, credentials, &endpoint.target)?;
            response = self.exchange(
                &endpoint,
                Some(auth_header.as_str()),
                maximum_snapshot_bytes,
            )?;
            if response.status == 401 {
                let refreshed = select_auth(&response.headers)?;
                if !matches!(refreshed, SelectedAuth::Digest(_)) {
                    return Err(CameraMediaExecutionError::Rejected);
                }
                let auth_header = authorization(&refreshed, credentials, &endpoint.target)?;
                response = self.exchange(
                    &endpoint,
                    Some(auth_header.as_str()),
                    maximum_snapshot_bytes,
                )?;
            }
        }
        validate_snapshot(response, maximum_snapshot_bytes)
    }

    fn exchange(
        &self,
        endpoint: &ReviewedEndpoint,
        authorization: Option<&str>,
        maximum_body_bytes: usize,
    ) -> Result<WireResponse, CameraMediaExecutionError> {
        let request = encode_request(endpoint, authorization)?;
        let timeout = Duration::from_millis(self.policy.timeout_ms);
        let maximum_wire_bytes = maximum_body_bytes
            .checked_add(self.policy.max_header_bytes)
            .ok_or(CameraMediaExecutionError::ResourceLimit)?;
        let response = match endpoint.scheme {
            EndpointScheme::Http => {
                let mut stream = TcpStream::connect_timeout(&endpoint.address, timeout)
                    .map_err(|_| CameraMediaExecutionError::Unavailable)?;
                stream
                    .set_read_timeout(Some(timeout))
                    .and_then(|_| stream.set_write_timeout(Some(timeout)))
                    .map_err(|_| CameraMediaExecutionError::Unavailable)?;
                write_request(&mut stream, request.as_slice())?;
                read_bounded(&mut stream, maximum_wire_bytes)?
            }
            EndpointScheme::Https => {
                let mut config = self.tls_config.clone();
                config.connect_timeout = timeout;
                config.read_timeout = Some(timeout);
                config.write_timeout = Some(timeout);
                let mut stream = self
                    .connector
                    .connect_addr(&endpoint.server_name, endpoint.address, &config)
                    .map_err(|_| CameraMediaExecutionError::Unavailable)?;
                write_request(&mut stream, request.as_slice())?;
                let response = read_bounded(&mut stream, maximum_wire_bytes)?;
                stream
                    .close_notify()
                    .map_err(|_| CameraMediaExecutionError::Unavailable)?;
                response
            }
        };
        decode_response(
            response.as_slice(),
            self.policy.max_header_bytes,
            maximum_body_bytes,
        )
    }
}

impl CameraMediaExecutor for CameraMediaHttpExecutor {
    type Stream = ();

    fn deliver(
        &mut self,
        execution: CameraMediaExecution<'_>,
    ) -> Result<CameraMediaExecutionResult<Self::Stream>, CameraMediaExecutionError> {
        if execution.kind() != CameraMediaKind::Snapshot {
            return Err(CameraMediaExecutionError::Rejected);
        }
        self.fetch_snapshot(execution)
            .map(CameraMediaExecutionResult::snapshot)
    }

    fn close_stream(
        &mut self,
        _stream: &mut Self::Stream,
    ) -> Result<(), CameraMediaExecutionError> {
        Err(CameraMediaExecutionError::Rejected)
    }
}

impl CameraMediaCredentialRegistry for CameraMediaHttpExecutor {
    type Credentials = CameraMediaHttpCredentials;
    type Error = CameraMediaHttpCredentialError;

    fn register_credentials(
        &mut self,
        entity_id: EntityId,
        credentials: Self::Credentials,
    ) -> Result<(), Self::Error> {
        CameraMediaHttpExecutor::register_credentials(self, entity_id, credentials)
    }

    fn unregister_credentials(&mut self, entity_id: &EntityId) -> bool {
        CameraMediaHttpExecutor::unregister_credentials(self, entity_id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EndpointScheme {
    Http,
    Https,
}

struct ReviewedEndpoint {
    scheme: EndpointScheme,
    server_name: String,
    address: SocketAddr,
    host_header: String,
    target: Zeroizing<String>,
}

fn parse_endpoint(
    endpoint_uri: &str,
    connection_target: Option<&smart_home_camera_media::CameraMediaConnectionTarget>,
    policy: &CameraMediaHttpPolicy,
) -> Result<ReviewedEndpoint, CameraMediaExecutionError> {
    if endpoint_uri.len() > MAX_ENDPOINT_BYTES {
        return Err(CameraMediaExecutionError::ResourceLimit);
    }
    let url = Url::parse(endpoint_uri).map_err(|_| CameraMediaExecutionError::Protocol)?;
    let target = connection_target.ok_or(CameraMediaExecutionError::Rejected)?;
    let host = url
        .host
        .as_deref()
        .ok_or(CameraMediaExecutionError::Protocol)?;
    let port = url
        .effective_port()
        .ok_or(CameraMediaExecutionError::Protocol)?;
    if url.userinfo.is_some()
        || url.fragment.is_some()
        || host.contains(['\r', '\n', '\0'])
        || !host.eq_ignore_ascii_case(target.canonical_host())
        || port != target.pinned_address().port()
    {
        return Err(CameraMediaExecutionError::Rejected);
    }
    let scheme = match url.scheme.as_str() {
        "https" => EndpointScheme::Https,
        "http"
            if policy.allow_plaintext_loopback
                && target.pinned_address().ip().is_loopback()
                && is_loopback_host(host) =>
        {
            EndpointScheme::Http
        }
        _ => return Err(CameraMediaExecutionError::Rejected),
    };
    if host
        .trim_matches(['[', ']'])
        .parse::<IpAddr>()
        .is_ok_and(|literal| literal != target.pinned_address().ip())
    {
        return Err(CameraMediaExecutionError::Rejected);
    }
    let target_text = match &url.query {
        Some(query) => format!("{}?{query}", url.path),
        None => url.path.clone(),
    };
    if !target_text.starts_with('/')
        || target_text.is_empty()
        || target_text.bytes().any(|byte| !byte.is_ascii_graphic())
    {
        return Err(CameraMediaExecutionError::Protocol);
    }
    let default_port = if scheme == EndpointScheme::Https {
        443
    } else {
        80
    };
    let host_text = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    let host_header = if port == default_port {
        host_text
    } else {
        format!("{host_text}:{port}")
    };
    Ok(ReviewedEndpoint {
        scheme,
        server_name: target.canonical_host().trim_matches(['[', ']']).to_string(),
        address: target.pinned_address(),
        host_header,
        target: Zeroizing::new(target_text),
    })
}

fn encode_request(
    endpoint: &ReviewedEndpoint,
    authorization: Option<&str>,
) -> Result<Zeroizing<Vec<u8>>, CameraMediaExecutionError> {
    if endpoint.host_header.contains(['\r', '\n', '\0'])
        || authorization.is_some_and(|value| value.contains(['\r', '\n', '\0']))
    {
        return Err(CameraMediaExecutionError::Protocol);
    }
    let mut request = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nAccept: image/jpeg, image/png, image/webp\r\nConnection: close\r\n",
        endpoint.target.as_str(), endpoint.host_header
    )
    .into_bytes();
    if let Some(value) = authorization {
        request.extend_from_slice(format!("Authorization: {value}\r\n").as_bytes());
    }
    request.extend_from_slice(b"\r\n");
    Ok(Zeroizing::new(request))
}

fn write_request(writer: &mut dyn Write, request: &[u8]) -> Result<(), CameraMediaExecutionError> {
    writer
        .write_all(request)
        .and_then(|_| writer.flush())
        .map_err(|_| CameraMediaExecutionError::Unavailable)
}

fn read_bounded(
    reader: &mut dyn Read,
    maximum: usize,
) -> Result<Zeroizing<Vec<u8>>, CameraMediaExecutionError> {
    let mut bytes = Zeroizing::new(Vec::new());
    let mut buffer = [0u8; 8192];
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|_| CameraMediaExecutionError::Unavailable)?;
        if read == 0 {
            return Ok(bytes);
        }
        if read > maximum.saturating_sub(bytes.len()) {
            return Err(CameraMediaExecutionError::ResourceLimit);
        }
        bytes.extend_from_slice(&buffer[..read]);
    }
}

struct WireResponse {
    status: u16,
    headers: Vec<Header>,
    body: Zeroizing<Vec<u8>>,
}

fn decode_response(
    bytes: &[u8],
    maximum_header_bytes: usize,
    maximum_body_bytes: usize,
) -> Result<WireResponse, CameraMediaExecutionError> {
    let parsed = parse_response_head(bytes).map_err(|_| CameraMediaExecutionError::Protocol)?;
    if parsed.body_offset > maximum_header_bytes {
        return Err(CameraMediaExecutionError::ResourceLimit);
    }
    let content_lengths = parsed
        .head
        .headers
        .iter()
        .filter(|header| header.name.eq_ignore_ascii_case("Content-Length"))
        .count();
    let transfer_encodings = parsed
        .head
        .headers
        .iter()
        .filter(|header| header.name.eq_ignore_ascii_case("Transfer-Encoding"))
        .count();
    if content_lengths > 1
        || transfer_encodings > 1
        || (content_lengths > 0 && transfer_encodings > 0)
    {
        return Err(CameraMediaExecutionError::Protocol);
    }
    if let Some(value) = find_header(&parsed.head.headers, "Transfer-Encoding") {
        if !value.trim().eq_ignore_ascii_case("chunked") {
            return Err(CameraMediaExecutionError::Protocol);
        }
    }
    let input = &bytes[parsed.body_offset..];
    let body = match parsed.body_kind {
        BodyKind::None => Vec::new(),
        BodyKind::ContentLength(expected) => {
            if expected > maximum_body_bytes {
                return Err(CameraMediaExecutionError::ResourceLimit);
            }
            if input.len() != expected {
                return Err(CameraMediaExecutionError::Protocol);
            }
            input.to_vec()
        }
        BodyKind::UntilEof => {
            if input.len() > maximum_body_bytes {
                return Err(CameraMediaExecutionError::ResourceLimit);
            }
            input.to_vec()
        }
        BodyKind::Chunked => decode_chunked(input, maximum_body_bytes)?,
    };
    Ok(WireResponse {
        status: parsed.head.status,
        headers: parsed.head.headers,
        body: Zeroizing::new(body),
    })
}

fn decode_chunked(input: &[u8], maximum: usize) -> Result<Vec<u8>, CameraMediaExecutionError> {
    let mut cursor = 0usize;
    let mut output = Vec::new();
    loop {
        let offset = input
            .get(cursor..)
            .ok_or(CameraMediaExecutionError::Protocol)?
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or(CameraMediaExecutionError::Protocol)?;
        let end = cursor + offset;
        let size_text = std::str::from_utf8(&input[cursor..end])
            .map_err(|_| CameraMediaExecutionError::Protocol)?
            .split(';')
            .next()
            .unwrap_or_default();
        let size = usize::from_str_radix(size_text.trim(), 16)
            .map_err(|_| CameraMediaExecutionError::Protocol)?;
        cursor = end + 2;
        if size == 0 {
            if input.get(cursor..) != Some(b"\r\n") {
                return Err(CameraMediaExecutionError::Protocol);
            }
            return Ok(output);
        }
        if size > maximum.saturating_sub(output.len()) {
            return Err(CameraMediaExecutionError::ResourceLimit);
        }
        let chunk_end = cursor
            .checked_add(size)
            .ok_or(CameraMediaExecutionError::ResourceLimit)?;
        if input.get(chunk_end..chunk_end + 2) != Some(b"\r\n") {
            return Err(CameraMediaExecutionError::Protocol);
        }
        output.extend_from_slice(&input[cursor..chunk_end]);
        cursor = chunk_end + 2;
    }
}

fn validate_snapshot(
    response: WireResponse,
    maximum: usize,
) -> Result<Vec<u8>, CameraMediaExecutionError> {
    match response.status {
        200 => {}
        401 | 403 | 407 | 429 => return Err(CameraMediaExecutionError::Rejected),
        300..=399 => return Err(CameraMediaExecutionError::Rejected),
        500..=599 => return Err(CameraMediaExecutionError::Unavailable),
        _ => return Err(CameraMediaExecutionError::Protocol),
    }
    if response.body.is_empty() {
        return Err(CameraMediaExecutionError::Protocol);
    }
    if response.body.len() > maximum {
        return Err(CameraMediaExecutionError::ResourceLimit);
    }
    if find_header(&response.headers, "Content-Encoding").is_some() {
        return Err(CameraMediaExecutionError::Protocol);
    }
    let media_type = find_header(&response.headers, "Content-Type")
        .and_then(|value| value.split(';').next())
        .map(str::trim)
        .ok_or(CameraMediaExecutionError::Protocol)?;
    let signature_matches = if media_type.eq_ignore_ascii_case("image/jpeg") {
        response.body.starts_with(&[0xff, 0xd8, 0xff])
    } else if media_type.eq_ignore_ascii_case("image/png") {
        response.body.starts_with(b"\x89PNG\r\n\x1a\n")
    } else if media_type.eq_ignore_ascii_case("image/webp") {
        response.body.len() >= 12
            && response.body.starts_with(b"RIFF")
            && response.body.get(8..12) == Some(b"WEBP")
    } else {
        false
    };
    if !signature_matches {
        return Err(CameraMediaExecutionError::Protocol);
    }
    Ok(response.body.to_vec())
}

enum SelectedAuth {
    Basic,
    Digest(DigestChallenge),
}

fn select_auth(headers: &[Header]) -> Result<SelectedAuth, CameraMediaExecutionError> {
    let challenges = headers
        .iter()
        .filter(|header| header.name.eq_ignore_ascii_case("WWW-Authenticate"))
        .map(|header| header.value.trim())
        .collect::<Vec<_>>();
    let digest = challenges
        .iter()
        .filter(|value| {
            value
                .split_ascii_whitespace()
                .next()
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case("Digest"))
        })
        .filter_map(|value| DigestChallenge::parse(value).ok())
        .max_by_key(|challenge| match challenge.algorithm() {
            DigestAlgorithm::Sha256 | DigestAlgorithm::Sha256Sess => 2,
            DigestAlgorithm::Md5 | DigestAlgorithm::Md5Sess => 1,
        });
    if let Some(challenge) = digest {
        return Ok(SelectedAuth::Digest(challenge));
    }
    if challenges.iter().any(|value| {
        value
            .split_ascii_whitespace()
            .next()
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("Basic"))
    }) {
        return Ok(SelectedAuth::Basic);
    }
    Err(CameraMediaExecutionError::Rejected)
}

fn authorization(
    auth: &SelectedAuth,
    credentials: &CameraMediaHttpCredentials,
    target: &str,
) -> Result<Zeroizing<String>, CameraMediaExecutionError> {
    match auth {
        SelectedAuth::Basic => {
            let raw = Zeroizing::new(format!(
                "{}:{}",
                credentials.username.as_str(),
                credentials.password.as_str()
            ));
            let encoded = Zeroizing::new(BASE64.encode(raw.as_bytes()));
            Ok(Zeroizing::new(format!("Basic {}", encoded.as_str())))
        }
        SelectedAuth::Digest(challenge) => {
            let nonce = Zeroizing::new(
                random_array::<16>().map_err(|_| CameraMediaExecutionError::Unavailable)?,
            );
            let client_nonce = Zeroizing::new(hex_bytes(nonce.as_slice()));
            challenge
                .authorization(
                    credentials.username.as_str(),
                    credentials.password.as_str(),
                    "GET",
                    target,
                    client_nonce.as_str(),
                    1,
                )
                .map_err(|_| CameraMediaExecutionError::Rejected)
        }
    }
}

fn hex_bytes(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(output, "{byte:02x}");
    }
    output
}

fn is_loopback_host(host: &str) -> bool {
    host == "localhost"
        || host == "[::1]"
        || host == "::1"
        || host == "127.0.0.1"
        || host.strip_prefix("127.").is_some_and(|suffix| {
            let octets = suffix.split('.').collect::<Vec<_>>();
            octets.len() == 3 && octets.iter().all(|octet| octet.parse::<u8>().is_ok())
        })
}

#[cfg(test)]
mod tests;
