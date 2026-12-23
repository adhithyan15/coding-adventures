//! `net.fetch` tests, grouped by D18V rule. No test touches DNS or a socket:
//! a fake resolver answers lookups, and a fake transport records the exact
//! bytes that would have gone on the wire and plays back a canned response.

use std::cell::RefCell;
use std::io::Write as _;
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chief_of_staff_agent_manifest::Capability;
use chief_of_staff_net_fetch::{
    body_budget, escaped_len, is_public, parse_request, read_limited, tool_definition,
    CredentialSource, Deadline, FetchError, FetchRequest, Limits, MonotonicClock, NetAllowlist,
    NetFetch, Resolver, TlsTransport, Transport, ALLOWED_REQUEST_HEADERS, ALLOWED_RESPONSE_HEADERS,
    MAX_RESPONSE_BODY_BYTES, MODEL_TOOL_RESULT_JSON_BYTES, NET_FETCH_TIMEOUT_SECONDS,
    NET_FETCH_TOOL_ID, RESULT_ENVELOPE_RESERVE_BYTES,
};
use coding_adventures_json_value::{parse, JsonValue};
use coding_adventures_zeroize::Zeroizing;

// ── Fakes ────────────────────────────────────────────────────────────────────

/// Real elapsed time. The crate ships no clock, so the tests bring their own.
struct TestClock(Instant);

impl MonotonicClock for TestClock {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }
}

fn test_clock() -> Arc<dyn MonotonicClock> {
    Arc::new(TestClock(Instant::now()))
}

struct FakeResolver(Vec<IpAddr>);

impl Resolver for FakeResolver {
    fn resolve(&self, _host: &str, port: u16) -> std::io::Result<Vec<SocketAddr>> {
        Ok(self.0.iter().map(|ip| SocketAddr::new(*ip, port)).collect())
    }
}

struct FailingResolver;

impl Resolver for FailingResolver {
    fn resolve(&self, _: &str, _: u16) -> std::io::Result<Vec<SocketAddr>> {
        Err(std::io::Error::other("nxdomain"))
    }
}

/// Records what was sent and returns `response`.
struct FakeTransport {
    response: Vec<u8>,
    sent: Mutex<Option<(String, SocketAddr, Vec<u8>)>>,
}

impl FakeTransport {
    fn returning(response: &[u8]) -> Self {
        Self {
            response: response.to_vec(),
            sent: Mutex::new(None),
        }
    }
    fn sent(&self) -> (String, SocketAddr, String) {
        let (name, address, bytes) = self.sent.lock().unwrap().clone().expect("nothing sent");
        (name, address, String::from_utf8(bytes).unwrap())
    }
    fn nothing_sent(&self) -> bool {
        self.sent.lock().unwrap().is_none()
    }
}

impl Transport for FakeTransport {
    fn exchange(
        &self,
        server_name: &str,
        address: SocketAddr,
        request: &[u8],
        limits: &Limits,
        _deadline: &Deadline,
    ) -> Result<Zeroizing<Vec<u8>>, FetchError> {
        *self.sent.lock().unwrap() = Some((server_name.to_string(), address, request.to_vec()));
        let mut reader = self.response.as_slice();
        read_limited(&mut reader, limits.max_wire_bytes)
    }
}

/// A lease store of one: hands the secret out once, and counts redemptions
/// so tests can prove a refusal did not consume it.
struct OneLease {
    vault_ref: &'static str,
    secret: &'static [u8],
    redeemed: RefCell<u32>,
    destinations: RefCell<Vec<String>>,
}

impl OneLease {
    fn new(secret: &'static [u8]) -> Self {
        Self {
            vault_ref: "vault-lease:abc",
            secret,
            redeemed: RefCell::new(0),
            destinations: RefCell::new(Vec::new()),
        }
    }
}

impl CredentialSource for OneLease {
    fn redeem(&self, vault_ref: &str, destination: &str) -> Result<Zeroizing<Vec<u8>>, FetchError> {
        self.destinations.borrow_mut().push(destination.to_string());
        if vault_ref != self.vault_ref || *self.redeemed.borrow() > 0 {
            return Err(FetchError::CredentialRefused);
        }
        *self.redeemed.borrow_mut() += 1;
        Ok(Zeroizing::new(self.secret.to_vec()))
    }
}

fn capability(action: &str, target: &str) -> Capability {
    Capability {
        category: "net".into(),
        action: action.into(),
        target: target.into(),
        justification: "test".into(),
    }
}

fn weather_allowlist() -> NetAllowlist {
    NetAllowlist::from_capabilities(&[
        capability("dns", "api.weather.gov"),
        capability("connect", "api.weather.gov:443"),
    ])
    .unwrap()
    .unwrap()
}

fn public() -> FakeResolver {
    FakeResolver(vec!["203.0.113.10".parse().unwrap()])
}

// 203.0.113.0/24 is documentation space, which `is_public` refuses; tests
// that should reach the transport use a genuinely public-looking address.
fn routable() -> FakeResolver {
    FakeResolver(vec!["93.184.215.14".parse().unwrap()])
}

fn request(json: &str) -> FetchRequest {
    parse_request(&parse(json).unwrap()).unwrap()
}

fn get(url: &str) -> FetchRequest {
    request(&format!(r#"{{"url":"{url}","method":"GET"}}"#))
}

const OK: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 13\r\nSet-Cookie: session=1\r\n\r\n{\"rain\":true}";

// ── Parsing (V-R4 and the input contract) ────────────────────────────────────

#[test]
fn parses_a_full_request() {
    let parsed = request(
        r#"{"url":"https://api.weather.gov/points/1,2","method":"POST",
            "headers":{"Accept":"application/json","user-agent":"me"},
            "body":"{}",
            "credential":{"vault_ref":"vault-lease:abc","header":"x-api-key","scheme":"Token"}}"#,
    );
    assert_eq!(
        parsed.headers[0],
        ("accept".to_string(), "application/json".to_string())
    );
    assert_eq!(parsed.body.as_deref(), Some("{}"));
    let credential = parsed.credential.as_ref().unwrap();
    assert!(
        !format!("{credential:?}").contains("abc"),
        "vault_ref is redacted"
    );
}

#[test]
fn refuses_every_malformed_argument() {
    let long_url = format!(
        r#"{{"url":"https://a.b/{}","method":"GET"}}"#,
        "x".repeat(2050)
    );
    let too_many: String = (0..17)
        .map(|i| format!(r#""accept{i}":"x""#))
        .collect::<Vec<_>>()
        .join(",");
    let cases = [
        r#"[]"#.to_string(),
        r#"{"url":"https://a.b","method":"GET","extra":1}"#.to_string(),
        r#"{"method":"GET"}"#.to_string(),
        r#"{"url":7,"method":"GET"}"#.to_string(),
        r#"{"url":"https://a.b","method":"DELETE"}"#.to_string(),
        r#"{"url":"https://a.b","url":"https://c.d","method":"GET"}"#.to_string(),
        long_url,
        r#"{"url":"https://a.b","method":"GET","headers":[]}"#.to_string(),
        format!(r#"{{"url":"https://a.b","method":"GET","headers":{{{too_many}}}}}"#),
        r#"{"url":"https://a.b","method":"GET","headers":{"cookie":"x"}}"#.to_string(),
        r#"{"url":"https://a.b","method":"GET","headers":{"authorization":"x"}}"#.to_string(),
        r#"{"url":"https://a.b","method":"GET","headers":{"accept":"a","Accept":"b"}}"#.to_string(),
        r#"{"url":"https://a.b","method":"GET","headers":{"accept":1}}"#.to_string(),
        r#"{"url":"https://a.b","method":"GET","headers":{"accept":"a\r\nx-evil: 1"}}"#.to_string(),
        format!(
            r#"{{"url":"https://a.b","method":"GET","headers":{{"accept":"{}"}}}}"#,
            "a".repeat(1025)
        ),
        r#"{"url":"https://a.b","method":"GET","body":"x"}"#.to_string(),
        r#"{"url":"https://a.b","method":"POST","body":5}"#.to_string(),
        format!(
            r#"{{"url":"https://a.b","method":"POST","body":"{}"}}"#,
            "a".repeat(64 * 1024 + 1)
        ),
        r#"{"url":"https://a.b","method":"GET","credential":"x"}"#.to_string(),
        r#"{"url":"https://a.b","method":"GET","credential":{"vault_ref":"r","header":"cookie"}}"#
            .to_string(),
        r#"{"url":"https://a.b","method":"GET","credential":{"vault_ref":"","header":"x-api-key"}}"#
            .to_string(),
        r#"{"url":"https://a.b","method":"GET","credential":{"vault_ref":"r","header":"x-api-key","scheme":"Digest"}}"#
            .to_string(),
        r#"{"url":"https://a.b","method":"GET","credential":{"vault_ref":"r","header":"x-api-key","scheme":1}}"#
            .to_string(),
        r#"{"url":"https://a.b","method":"GET","credential":{"vault_ref":"r","header":"x-api-key","value":"s3cret"}}"#
            .to_string(),
    ];
    for case in cases {
        let error = parse_request(&parse(&case).unwrap()).unwrap_err();
        assert!(
            matches!(error, FetchError::InvalidRequest(_)),
            "{case}: {error:?}"
        );
        assert_eq!(error.kind(), "invalid_request");
        assert!(error.to_string().starts_with("net.fetch invalid_request:"));
    }
}

#[test]
fn null_optional_fields_are_absent() {
    let parsed =
        request(r#"{"url":"https://a.b","method":"GET","headers":null,"credential":null}"#);
    assert!(parsed.headers.is_empty() && parsed.credential.is_none());
}

// ── Authorization (V-A1, V-A3) ───────────────────────────────────────────────

#[test]
fn a_manifest_without_net_connect_yields_no_allowlist() {
    assert!(NetAllowlist::from_capabilities(&[]).unwrap().is_none());
    assert!(NetAllowlist::from_capabilities(&[capability("dns", "a.b")])
        .unwrap()
        .is_none());
    let mut fs = capability("connect", "a.b:443");
    fs.category = "fs".into();
    assert!(NetAllowlist::from_capabilities(&[fs]).unwrap().is_none());
}

#[test]
fn a_malformed_signed_target_is_an_error_not_a_skip() {
    let error =
        NetAllowlist::from_capabilities(&[capability("connect", "*.weather.gov:443")]).unwrap_err();
    assert!(matches!(error, FetchError::InvalidRequest(_)));
}

#[test]
fn only_exact_declared_https_targets_are_authorized() {
    let allowlist = weather_allowlist();
    let target = allowlist
        .authorize("https://API.weather.gov./points/1?x=2")
        .unwrap();
    assert_eq!(target.host, "api.weather.gov");
    assert_eq!(target.port, 443);
    assert_eq!(target.path_and_query, "/points/1?x=2");
    assert_eq!(
        allowlist
            .authorize("https://api.weather.gov")
            .unwrap()
            .path_and_query,
        "/"
    );

    for refused in [
        "http://api.weather.gov/",
        "https://evil.example/",
        "https://sub.api.weather.gov/",
        "https://api.weather.gov:8443/",
        "https://user@api.weather.gov/",
        "https://api.weather.gov/#frag",
        "not a url",
    ] {
        assert_eq!(
            allowlist.authorize(refused),
            Err(FetchError::Unauthorized),
            "{refused}"
        );
    }
}

#[test]
fn ip_literal_hosts_are_refused_even_when_declared() {
    let allowlist = NetAllowlist::from_capabilities(&[
        capability("dns", "127.0.0.1"),
        capability("connect", "127.0.0.1:443"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(
        allowlist.authorize("https://127.0.0.1/"),
        Err(FetchError::Unauthorized)
    );
}

// ── Addresses (V-R2) ─────────────────────────────────────────────────────────

#[test]
fn is_public_refuses_every_internal_range() {
    for internal in [
        "127.0.0.1",
        "10.1.2.3",
        "172.16.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "100.64.0.1",
        "0.0.0.0",
        "0.1.2.3",
        "255.255.255.255",
        "224.0.0.1",
        "192.0.2.1",
        "198.51.100.1",
        "203.0.113.1",
        "192.0.0.8",
        "198.18.0.1",
        "240.0.0.1",
        "::1",
        "::",
        "fc00::1",
        "fd12::1",
        "fe80::1",
        "fec0::1",
        "ff02::1",
        "2001:db8::1",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "::7f00:1",
    ] {
        assert!(
            !is_public(internal.parse().unwrap()),
            "{internal} must be refused"
        );
    }
    for external in [
        "93.184.215.14",
        "1.1.1.1",
        "2606:4700::1111",
        "::ffff:8.8.8.8",
    ] {
        assert!(is_public(external.parse().unwrap()), "{external} is public");
    }
}

#[test]
fn a_name_resolving_to_any_internal_address_is_refused_before_sending() {
    let transport = FakeTransport::returning(OK);
    let mixed = FakeResolver(vec![
        "93.184.215.14".parse().unwrap(),
        "127.0.0.1".parse().unwrap(),
    ]);
    let fetch = NetFetch::new(mixed, &transport, test_clock());
    let error = fetch
        .execute(&weather_allowlist(), &get("https://api.weather.gov/"), None)
        .unwrap_err();
    assert_eq!(error, FetchError::AddressRefused);
    assert!(transport.nothing_sent());

    let documentation = NetFetch::new(public(), FakeTransport::returning(OK), test_clock());
    assert_eq!(
        documentation
            .execute(&weather_allowlist(), &get("https://api.weather.gov/"), None)
            .unwrap_err(),
        FetchError::AddressRefused
    );
    let empty = NetFetch::new(
        FakeResolver(vec![]),
        FakeTransport::returning(OK),
        test_clock(),
    );
    assert_eq!(
        empty
            .execute(&weather_allowlist(), &get("https://api.weather.gov/"), None)
            .unwrap_err(),
        FetchError::AddressRefused
    );
    let failing = NetFetch::new(FailingResolver, FakeTransport::returning(OK), test_clock());
    assert_eq!(
        failing
            .execute(&weather_allowlist(), &get("https://api.weather.gov/"), None)
            .unwrap_err(),
        FetchError::Network
    );
}

#[test]
fn the_connection_goes_to_the_checked_address_with_the_host_as_server_name() {
    let transport = FakeTransport::returning(OK);
    NetFetch::new(routable(), &transport, test_clock())
        .execute(
            &weather_allowlist(),
            &get("https://api.weather.gov/x"),
            None,
        )
        .unwrap();
    let (server_name, address, _) = transport.sent();
    assert_eq!(server_name, "api.weather.gov");
    assert_eq!(address, "93.184.215.14:443".parse().unwrap());
}

// ── The wire and the response (V-R3..R7) ─────────────────────────────────────

#[test]
fn an_unauthenticated_get_sends_only_daemon_owned_and_allowlisted_headers() {
    let transport = FakeTransport::returning(OK);
    let response = NetFetch::new(routable(), &transport, test_clock())
        .execute(
            &weather_allowlist(),
            &request(r#"{"url":"https://api.weather.gov/p?q=1","method":"GET","headers":{"accept":"application/json"}}"#),
            None,
        )
        .unwrap();
    let (_, _, wire) = transport.sent();
    assert_eq!(
        wire,
        "GET /p?q=1 HTTP/1.1\r\nhost: api.weather.gov\r\naccept: application/json\r\n\
         user-agent: chief-of-staff-net-fetch/0.1\r\naccept-encoding: identity\r\n\
         connection: close\r\n\r\n"
    );
    assert_eq!(response.status, 200);
    assert_eq!(response.body, r#"{"rain":true}"#);
    assert!(!response.truncated);
    // V-R6: set-cookie never reaches the model.
    assert_eq!(
        response.headers,
        vec![
            ("content-type".to_string(), "application/json".to_string()),
            ("content-length".to_string(), "13".to_string()),
        ]
    );
    let json = response.to_json();
    assert!(matches!(&json, JsonValue::Object(fields) if fields.len() == 4));
}

#[test]
fn post_sends_its_body_with_a_length_and_a_custom_user_agent_wins() {
    let allowlist = NetAllowlist::from_capabilities(&[
        capability("dns", "api.example.com"),
        capability("connect", "api.example.com:8443"),
    ])
    .unwrap()
    .unwrap();
    let transport = FakeTransport::returning(OK);
    NetFetch::new(routable(), &transport, test_clock())
        .execute(
            &allowlist,
            &request(r#"{"url":"https://api.example.com:8443/v","method":"POST","headers":{"user-agent":"me/1"},"body":"{\"a\":1}"}"#),
            None,
        )
        .unwrap();
    let (_, address, wire) = transport.sent();
    assert_eq!(address.port(), 8443);
    assert!(
        wire.starts_with("POST /v HTTP/1.1\r\nhost: api.example.com:8443\r\nuser-agent: me/1\r\n")
    );
    assert!(!wire.contains("chief-of-staff-net-fetch"));
    assert!(wire.ends_with("content-length: 7\r\n\r\n{\"a\":1}"));
}

#[test]
fn redirects_are_returned_not_followed() {
    let transport = FakeTransport::returning(
        b"HTTP/1.1 302 Found\r\nLocation: https://evil.example/steal\r\nContent-Length: 0\r\n\r\n",
    );
    let response = NetFetch::new(routable(), &transport, test_clock())
        .execute(&weather_allowlist(), &get("https://api.weather.gov/"), None)
        .unwrap();
    assert_eq!(response.status, 302);
    assert_eq!(
        response.headers,
        vec![
            (
                "location".to_string(),
                "https://evil.example/steal".to_string()
            ),
            ("content-length".to_string(), "0".to_string()),
        ]
    );
}

fn fetch_raw(raw: &[u8]) -> Result<chief_of_staff_net_fetch::FetchResponse, FetchError> {
    NetFetch::new(routable(), FakeTransport::returning(raw), test_clock()).execute(
        &weather_allowlist(),
        &get("https://api.weather.gov/"),
        None,
    )
}

#[test]
fn bodies_decode_by_length_chunks_or_eof() {
    let chunked = fetch_raw(
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nwiki\r\n5\r\npedia\r\n0\r\n\r\n",
    )
    .unwrap();
    assert_eq!(chunked.body, "wikipedia");
    let eof = fetch_raw(b"HTTP/1.0 200 OK\r\n\r\nuntil the end").unwrap();
    assert_eq!(eof.body, "until the end");
    let empty = fetch_raw(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap();
    assert_eq!(empty.body, "");
}

#[test]
fn malformed_responses_are_protocol_errors() {
    for raw in [
        &b"not http at all"[..],
        b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\nshort",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nwi",
        b"garbage\r\n\r\n",
    ] {
        assert_eq!(fetch_raw(raw).unwrap_err(), FetchError::Protocol, "{raw:?}");
    }
    let mut huge_head = b"HTTP/1.1 200 OK\r\n".to_vec();
    huge_head.extend(std::iter::repeat_n(b'x', 40 * 1024));
    huge_head.extend_from_slice(b": y\r\n\r\n");
    assert_eq!(fetch_raw(&huge_head).unwrap_err(), FetchError::Protocol);
}

#[test]
fn binary_bodies_are_refused() {
    assert_eq!(
        fetch_raw(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n\xff\xfe").unwrap_err(),
        FetchError::BinaryBody
    );
}

#[test]
fn oversized_bodies_are_truncated_at_the_bound() {
    let body = "a".repeat(MAX_RESPONSE_BODY_BYTES + 100);
    let mut raw = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes();
    raw.extend_from_slice(body.as_bytes());
    let response = fetch_raw(&raw).unwrap();
    assert!(response.truncated);
    assert_eq!(response.body.len(), body_budget(&response.headers));

    // A stream that never ends is cut at the wire limit, not read forever.
    let mut endless = b"HTTP/1.0 200 OK\r\n\r\n".to_vec();
    endless.extend(std::iter::repeat_n(b'b', 400 * 1024));
    let response = fetch_raw(&endless).unwrap();
    assert!(response.truncated);
    assert_eq!(response.body.len(), body_budget(&response.headers));
}

// ── Credentials (V-S1..S6) ───────────────────────────────────────────────────

const LEASED: &str = r#"{"url":"https://api.weather.gov/k","method":"GET",
    "credential":{"vault_ref":"vault-lease:abc","header":"authorization","scheme":"Bearer"}}"#;

#[test]
fn a_leased_secret_goes_into_exactly_one_header_and_is_consumed_once() {
    let lease = OneLease::new(b"tok-1234567890");
    let transport = FakeTransport::returning(OK);
    NetFetch::new(routable(), &transport, test_clock())
        .execute(&weather_allowlist(), &request(LEASED), Some(&lease))
        .unwrap();
    let (_, _, wire) = transport.sent();
    assert_eq!(wire.matches("tok-1234567890").count(), 1);
    assert!(wire.contains("\r\nauthorization: Bearer tok-1234567890\r\n"));
    assert_eq!(*lease.redeemed.borrow(), 1);

    // The lease is single-use: a second call is refused by the source.
    let again = NetFetch::new(routable(), FakeTransport::returning(OK), test_clock())
        .execute(&weather_allowlist(), &request(LEASED), Some(&lease))
        .unwrap_err();
    assert_eq!(again, FetchError::CredentialRefused);
}

#[test]
fn every_echo_of_the_secret_is_masked_in_place() {
    let body = "bad header 'Bearer tok-1234567890' (token tok-1234567890 is unknown)";
    let echo = format!(
        "HTTP/1.1 401 Unauthorized\r\nContent-Type: text/plain\r\nETag: tok-1234567890\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let lease = OneLease::new(b"tok-1234567890");
    let response = NetFetch::new(
        routable(),
        FakeTransport::returning(echo.as_bytes()),
        test_clock(),
    )
    .execute(&weather_allowlist(), &request(LEASED), Some(&lease))
    .unwrap();
    assert!(!response.body.contains("tok-"), "{}", response.body);
    assert!(
        !response.body.contains("Bearer"),
        "the whole header value is one masked run"
    );
    // Same length, so Content-Length still framed the body exactly.
    assert_eq!(response.body.len(), body.len());
    assert!(response.body.starts_with("bad header '*"));
    assert!(response
        .headers
        .iter()
        .all(|(_, value)| !value.contains("tok-")));
    // V-S7: the lease source was told where the secret is going.
    assert_eq!(
        *lease.destinations.borrow(),
        vec!["api.weather.gov:443".to_string()]
    );
}

#[test]
fn json_escaped_and_percent_encoded_echoes_are_masked_too() {
    let secret: &'static [u8] = b"abc/def\"ghi+jkl";
    let body = r#"{"echo":"abc\/def\"ghi+jkl","url":"https://x/?k=abc%2Fdef%22ghi%2Bjkl"}"#;
    let raw = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let call = request(
        r#"{"url":"https://api.weather.gov/","method":"GET",
            "credential":{"vault_ref":"vault-lease:abc","header":"x-api-key"}}"#,
    );
    let response = NetFetch::new(
        routable(),
        FakeTransport::returning(raw.as_bytes()),
        test_clock(),
    )
    .execute(&weather_allowlist(), &call, Some(&OneLease::new(secret)))
    .unwrap();
    for fragment in ["abc", "def", "ghi", "jkl"] {
        assert!(
            !response.body.contains(fragment),
            "{fragment}: {}",
            response.body
        );
    }
}

#[test]
fn an_echo_straddling_the_wire_cut_is_masked_up_to_the_cut() {
    // Pad an endless body so the echo begins a few bytes before the wire
    // limit; only a prefix of the secret makes it into the buffer.
    let limits = Limits::default();
    let head = b"HTTP/1.0 200 OK\r\n\r\n";
    let mut raw = head.to_vec();
    raw.extend(std::iter::repeat_n(
        b'.',
        limits.max_wire_bytes - head.len() - 5,
    ));
    raw.extend_from_slice(b"tok-1234567890 and more");
    let lease = OneLease::new(b"tok-1234567890");
    let response = NetFetch::new(routable(), FakeTransport::returning(&raw), test_clock())
        .execute(
            &weather_allowlist(),
            &request(
                r#"{"url":"https://api.weather.gov/","method":"GET",
                    "credential":{"vault_ref":"vault-lease:abc","header":"x-api-key"}}"#,
            ),
            Some(&lease),
        )
        .unwrap();
    assert!(response.truncated);
    // The body bound cuts before the straddling echo; what survives has no
    // trace of it, and the raw tail that held "tok-1" was masked anyway.
    assert!(!response.body.contains("tok"));
}

#[test]
fn request_lines_cannot_be_smuggled_through_the_url() {
    let transport = FakeTransport::returning(OK);
    for smuggling in [
        "https://api.weather.gov/a\\r\\nx-evil: 1",
        "https://api.weather.gov/a b",
        "https://api.weather.gov/?q=1\\nHost: evil",
    ] {
        let call = request(&format!(r#"{{"url":"{smuggling}","method":"GET"}}"#));
        assert_eq!(
            NetFetch::new(routable(), &transport, test_clock())
                .execute(&weather_allowlist(), &call, None)
                .unwrap_err(),
            FetchError::Unauthorized,
            "{smuggling}"
        );
    }
    assert!(transport.nothing_sent());
}

#[test]
fn hostile_chunk_sizes_are_protocol_errors_not_panics() {
    for raw in [
        &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\nab"[..],
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nfffffffffffffffe\r\nab\r\n",
    ] {
        assert_eq!(fetch_raw(raw).unwrap_err(), FetchError::Protocol);
    }
    let mut long_line = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1;".to_vec();
    long_line.extend(std::iter::repeat_n(b'x', 200));
    long_line.extend_from_slice(b"\r\na\r\n0\r\n\r\n");
    assert_eq!(fetch_raw(&long_line).unwrap_err(), FetchError::Protocol);
    let mut unterminated = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
    unterminated.extend(std::iter::repeat_n(b'1', 200));
    assert_eq!(fetch_raw(&unterminated).unwrap_err(), FetchError::Protocol);
}

#[test]
fn ipv6_is_global_unicast_only() {
    for refused in [
        "64:ff9b::a00:1", // NAT64 to 10.0.0.1
        "64:ff9b:1::1",   // local-use NAT64
        "2002:a00:1::1",  // 6to4 embedding 10.0.0.1
        "2001::1",        // Teredo
        "2001:2::1",      // benchmarking
        "2001:10::1",     // ORCHID
        "2001:20::1",     // ORCHIDv2
        "::ffff:0:a00:1", // IPv4-translated
        "100::1",         // discard
    ] {
        assert!(!is_public(refused.parse().unwrap()), "{refused}");
    }
    assert!(is_public("2a00:1450:4001:80b::200e".parse().unwrap()));
}

#[test]
fn refusals_before_the_network_never_consume_the_lease() {
    // V-S6: an unauthorized URL, then an internal address.
    let lease = OneLease::new(b"tok-1234567890");
    let unauthorized = request(
        r#"{"url":"https://evil.example/","method":"GET",
            "credential":{"vault_ref":"vault-lease:abc","header":"x-api-key"}}"#,
    );
    let transport = FakeTransport::returning(OK);
    assert_eq!(
        NetFetch::new(routable(), &transport, test_clock())
            .execute(&weather_allowlist(), &unauthorized, Some(&lease))
            .unwrap_err(),
        FetchError::Unauthorized
    );
    let internal = FakeResolver(vec!["10.0.0.5".parse().unwrap()]);
    assert_eq!(
        NetFetch::new(internal, &transport, test_clock())
            .execute(&weather_allowlist(), &request(LEASED), Some(&lease))
            .unwrap_err(),
        FetchError::AddressRefused
    );
    assert_eq!(*lease.redeemed.borrow(), 0);
    assert!(transport.nothing_sent());
}

#[test]
fn credentials_without_a_source_or_with_unusable_secrets_are_refused() {
    let transport = FakeTransport::returning(OK);
    let fetch = NetFetch::new(routable(), &transport, test_clock());
    assert_eq!(
        fetch
            .execute(&weather_allowlist(), &request(LEASED), None)
            .unwrap_err(),
        FetchError::CredentialRefused
    );
    for bad in [&b"short"[..], b"has a space in it", b"new\r\nline-header"] {
        let lease = OneLease::new(Box::leak(bad.to_vec().into_boxed_slice()));
        assert_eq!(
            fetch
                .execute(&weather_allowlist(), &request(LEASED), Some(&lease))
                .unwrap_err(),
            FetchError::CredentialRefused
        );
    }
    assert!(
        transport.nothing_sent(),
        "nothing reaches the wire with a bad secret"
    );
}

#[test]
fn errors_carry_no_request_or_response_text() {
    for error in [
        FetchError::Unauthorized,
        FetchError::CredentialRefused,
        FetchError::AddressRefused,
        FetchError::Network,
        FetchError::Tls,
        FetchError::Protocol,
        FetchError::BinaryBody,
        FetchError::Timeout,
    ] {
        assert_eq!(error.to_string(), format!("net.fetch {}", error.kind()));
    }
}

// ── The D18D definition ──────────────────────────────────────────────────────

#[test]
fn the_definition_publishes_the_header_allowlist_and_names_no_agent() {
    let definition = tool_definition();
    assert_eq!(definition.tool_id, NET_FETCH_TOOL_ID);
    let schema = format!("{:?}", definition.input_schema);
    for header in ALLOWED_REQUEST_HEADERS {
        assert!(schema.contains(header));
    }
    assert!(!schema.contains("cookie"));
    // D18S S-I7: the tool surface names no agent identity.
    assert!(chief_of_staff_tool_api::tools_naming_another_agent(&[definition]).is_empty());
}

// Transports by reference, so tests can inspect what was sent afterwards.
impl Transport for &FakeTransport {
    fn exchange(
        &self,
        server_name: &str,
        address: SocketAddr,
        request: &[u8],
        limits: &Limits,
        deadline: &Deadline,
    ) -> Result<Zeroizing<Vec<u8>>, FetchError> {
        (**self).exchange(server_name, address, request, limits, deadline)
    }
}

// ── Remaining branches: every header and scheme, the production pieces ───────

#[test]
fn every_credential_header_and_scheme_is_written_verbatim() {
    for (header, scheme, expected) in [
        ("x-api-key", None, "x-api-key: tok-1234567890"),
        (
            "x-auth-token",
            Some("Token"),
            "x-auth-token: Token tok-1234567890",
        ),
        (
            "authorization",
            Some("Basic"),
            "authorization: Basic tok-1234567890",
        ),
    ] {
        let scheme = scheme.map_or(String::new(), |s| format!(r#","scheme":"{s}""#));
        let call = request(&format!(
            r#"{{"url":"https://api.weather.gov/","method":"GET",
                "credential":{{"vault_ref":"vault-lease:abc","header":"{header}"{scheme}}}}}"#
        ));
        let transport = FakeTransport::returning(OK);
        NetFetch::new(routable(), &transport, test_clock())
            .execute(
                &weather_allowlist(),
                &call,
                Some(&OneLease::new(b"tok-1234567890")),
            )
            .unwrap();
        assert!(transport.sent().2.contains(expected), "{expected}");
    }
}

#[test]
fn bodies_past_the_wire_limit_are_truncated_whatever_their_framing() {
    let big = "c".repeat(400 * 1024);
    let mut by_length =
        format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", big.len()).into_bytes();
    by_length.extend_from_slice(big.as_bytes());
    let response = fetch_raw(&by_length).unwrap();
    assert!(response.truncated);
    assert_eq!(response.body.len(), body_budget(&response.headers));

    let mut chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
    for _ in 0..3 {
        chunked.extend_from_slice(format!("{:x}\r\n", 100 * 1024).as_bytes());
        chunked.extend(std::iter::repeat_n(b'd', 100 * 1024));
        chunked.extend_from_slice(b"\r\n");
    }
    chunked.extend_from_slice(b"0\r\n\r\n");
    let response = fetch_raw(&chunked).unwrap();
    assert!(response.truncated);
    assert_eq!(response.body.len(), body_budget(&response.headers));
}

struct BrokenTransport;

impl Transport for BrokenTransport {
    fn exchange(
        &self,
        _: &str,
        _: SocketAddr,
        _: &[u8],
        _: &Limits,
        _: &Deadline,
    ) -> Result<Zeroizing<Vec<u8>>, FetchError> {
        Err(FetchError::Timeout)
    }
}

#[test]
fn transport_failures_surface_as_their_kind() {
    assert_eq!(
        NetFetch::new(routable(), BrokenTransport, test_clock())
            .execute(&weather_allowlist(), &get("https://api.weather.gov/"), None)
            .unwrap_err(),
        FetchError::Timeout
    );
}

#[test]
fn read_limited_retries_interrupts_tolerates_unclean_eof_and_reports_errors() {
    use std::io::{Error, ErrorKind, Read};
    struct Script(Vec<Result<&'static [u8], ErrorKind>>);
    impl Read for Script {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            match self.0.pop() {
                None => Ok(0),
                Some(Ok(bytes)) => {
                    buf[..bytes.len()].copy_from_slice(bytes);
                    Ok(bytes.len())
                }
                Some(Err(kind)) => Err(Error::from(kind)),
            }
        }
    }
    // Popped from the back: "ab", an interrupt, "cd", then an unclean EOF.
    let mut script = Script(vec![
        Err(ErrorKind::UnexpectedEof),
        Ok(b"cd"),
        Err(ErrorKind::Interrupted),
        Ok(b"ab"),
    ]);
    assert_eq!(&*read_limited(&mut script, 64).unwrap(), b"abcd");
    let mut reset = Script(vec![Err(ErrorKind::ConnectionReset)]);
    assert_eq!(
        read_limited(&mut reset, 64).err().unwrap(),
        FetchError::Network
    );
    let mut timeout = Script(vec![Err(ErrorKind::TimedOut)]);
    assert_eq!(
        read_limited(&mut timeout, 64).err().unwrap(),
        FetchError::Timeout
    );
}

#[test]
fn the_system_resolver_answers_from_the_host_table() {
    // `localhost` resolves from /etc/hosts (or its platform equivalent)
    // without touching the network.
    let answers = chief_of_staff_net_fetch::SystemResolver
        .resolve("localhost", 443)
        .unwrap();
    assert!(answers.iter().all(|address| address.ip().is_loopback()));
    assert!(chief_of_staff_net_fetch::SystemResolver
        .resolve("", 443)
        .is_err());
}

#[test]
fn the_tls_transport_reports_a_refused_connection_as_network() {
    // Port 1 on loopback is closed in any sane test environment; the call
    // must fail at TCP connect, before any TLS byte, with a bounded kind.
    let closed: SocketAddr = "127.0.0.1:1".parse().unwrap();
    let error = chief_of_staff_net_fetch::TlsTransport
        .exchange(
            "localhost",
            closed,
            b"GET / HTTP/1.1\r\n\r\n",
            &Limits::default(),
            &Deadline::after(test_clock(), Limits::default().total_timeout),
        )
        .err()
        .unwrap();
    assert!(
        matches!(
            error,
            FetchError::Network | FetchError::Timeout | FetchError::Tls
        ),
        "{error:?}"
    );
    // And the production composition is constructible.
    let _ = NetFetch::production(test_clock());
}

// ── Round-2 review: chunk-split echoes, and no tail oracle ───────────────────

const KEYED: &str = r#"{"url":"https://api.weather.gov/","method":"GET",
    "credential":{"vault_ref":"vault-lease:abc","header":"authorization","scheme":"Bearer"}}"#;

#[test]
fn an_echo_split_across_chunks_is_masked_after_reassembly() {
    // "Bearer tok-1234567890" arrives as "...Bear" | "er tok-1234" | "567890...".
    let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
                9\r\nseen Bear\r\nb\r\ner tok-1234\r\n9\r\n567890 ok\r\n0\r\n\r\n";
    let response = NetFetch::new(routable(), FakeTransport::returning(raw), test_clock())
        .execute(
            &weather_allowlist(),
            &request(KEYED),
            Some(&OneLease::new(b"tok-1234567890")),
        )
        .unwrap();
    assert!(!response.body.contains("tok-"), "{}", response.body);
    assert!(!response.body.contains("1234567890"), "{}", response.body);
    assert_eq!(response.body, "seen ********************* ok");
}

#[test]
fn a_truncated_body_loses_the_same_tail_whatever_its_content() {
    // Two responses cut at the wire limit, identical except whether the last
    // bytes are a correct guess at the secret's prefix. The model must not be
    // able to tell them apart from what comes back.
    let limits = Limits::default();
    let head = b"HTTP/1.0 200 OK\r\n\r\n";
    let build = |tail: &[u8]| {
        let mut raw = head.to_vec();
        raw.extend(std::iter::repeat_n(
            b'.',
            limits.max_wire_bytes - head.len() - tail.len(),
        ));
        raw.extend_from_slice(tail);
        raw
    };
    let right = build(b"tok-12");
    let wrong = build(b"xyz-12");
    let fetch = |raw: &[u8]| {
        NetFetch::new(routable(), FakeTransport::returning(raw), test_clock())
            .execute(
                &weather_allowlist(),
                &request(KEYED),
                Some(&OneLease::new(b"tok-1234567890")),
            )
            .unwrap()
    };
    let (a, b) = (fetch(&right), fetch(&wrong));
    assert!(a.truncated && b.truncated);
    assert_eq!(
        a.body, b.body,
        "the tail treatment must not depend on content"
    );
    assert!(!a.body.contains("tok"));
}

#[test]
fn unauthenticated_truncation_keeps_the_full_bounded_body() {
    // The tail drop exists only to protect a secret; with no credential,
    // nothing is dropped beyond the documented bound.
    let mut endless = b"HTTP/1.0 200 OK\r\n\r\n".to_vec();
    endless.extend(std::iter::repeat_n(b'b', 400 * 1024));
    let response = fetch_raw(&endless).unwrap();
    assert_eq!(response.body.len(), body_budget(&response.headers));
}

// ── Tool-result bound (D18V V-R5a) ───────────────────────────────────────────

/// What the host data plane's codec sees: the tool output as one `serde_json`
/// value, encoded compactly.
fn encoded_output_len(response: &chief_of_staff_net_fetch::FetchResponse) -> usize {
    let text = coding_adventures_json_serializer::serialize(&response.to_json()).unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    serde_json::to_vec(&value).unwrap().len()
}

fn fetch_body(body: &str, headers: &str) -> chief_of_staff_net_fetch::FetchResponse {
    let mut raw = format!(
        "HTTP/1.1 200 OK\r\n{headers}Content-Length: {}\r\n\r\n",
        body.len()
    )
    .into_bytes();
    raw.extend_from_slice(body.as_bytes());
    fetch_raw(&raw).unwrap()
}

#[test]
fn a_100_kib_body_is_cut_to_fit_the_tool_result_codec() {
    let response = fetch_body(&"a".repeat(100 * 1024), "");
    assert!(response.truncated);
    assert!(encoded_output_len(&response) <= MODEL_TOOL_RESULT_JSON_BYTES);
}

#[test]
fn a_100_kib_body_of_control_characters_is_cut_to_fit_the_tool_result_codec() {
    // Each U+0001 escapes to `\u0001`: six bytes on the wire.
    let response = fetch_body(&"\u{1}".repeat(100 * 1024), "");
    assert!(response.truncated);
    assert!(encoded_output_len(&response) <= MODEL_TOOL_RESULT_JSON_BYTES);
    assert!(!response.body.is_empty(), "something useful must survive");
}

#[test]
fn quotes_and_multibyte_text_are_measured_by_their_escaped_size() {
    for unit in ["\"", "\\", "\n", "é", "日", "😀"] {
        let response = fetch_body(&unit.repeat(100 * 1024 / unit.len()), "");
        assert!(response.truncated, "{unit:?}");
        assert!(
            encoded_output_len(&response) <= MODEL_TOOL_RESULT_JSON_BYTES,
            "{unit:?}"
        );
        // The cut is as late as the budget allows: one more character would not fit.
        // (The budget is measured against the body alone; the 128-byte
        // reserve is slack on top.)
        let used: usize = response.body.chars().map(escaped_len).sum();
        let next = escaped_len(unit.chars().next().unwrap());
        assert!(
            used + next > body_budget(&response.headers),
            "{unit:?}: {used} + {next}"
        );
    }
}

#[test]
fn a_body_that_fits_is_returned_whole_and_untruncated() {
    let response = fetch_body(&"a".repeat(30 * 1024), "");
    assert!(!response.truncated);
    assert_eq!(response.body.len(), 30 * 1024);
}

#[test]
fn response_headers_cannot_starve_the_body_budget() {
    // Eight allowlisted names, each repeated, each at the value limit, plus
    // one over the limit and one with a control character.
    let mut headers = String::new();
    // (`content-length` is the framing, so `fetch_body` supplies it.)
    for name in ALLOWED_RESPONSE_HEADERS
        .iter()
        .filter(|name| **name != "content-length")
    {
        headers.push_str(&format!("{name}: {}\r\n", "\"".repeat(1024)));
    }
    headers.push_str("content-type: duplicate\r\n");
    headers.push_str(&format!("x-ignored: {}\r\n", "y".repeat(200)));
    let response = fetch_body(&"b".repeat(100 * 1024), &headers);
    assert!(encoded_output_len(&response) <= MODEL_TOOL_RESULT_JSON_BYTES);
    assert!(response.body.len() >= 8 * 1024, "{}", response.body.len());
    // Only the first occurrence of each name is kept.
    assert!(response.headers.len() <= ALLOWED_RESPONSE_HEADERS.len());

    let oversized = fetch_body("x", &format!("location: {}\r\n", "z".repeat(1025)));
    assert!(oversized.headers.iter().all(|(name, _)| name != "location"));
}

#[test]
fn the_budget_is_pinned_to_the_codec_bound() {
    assert_eq!(
        MODEL_TOOL_RESULT_JSON_BYTES,
        chief_of_staff_host_control_protocol::MAX_MODEL_TOOL_JSON_BYTES
    );
    // The documented formula, for a response with no headers (`{}`).
    assert_eq!(
        body_budget(&[]),
        MODEL_TOOL_RESULT_JSON_BYTES - RESULT_ENVELOPE_RESERVE_BYTES - 2
    );
    // The reserve really covers the envelope: the fixed keys at their longest.
    let empty = chief_of_staff_net_fetch::FetchResponse {
        status: 599,
        headers: Vec::new(),
        body: String::new(),
        truncated: false,
    };
    assert!(encoded_output_len(&empty) <= RESULT_ENVELOPE_RESERVE_BYTES + 2);
}

#[test]
fn escaped_length_agrees_with_the_codecs_json_encoder() {
    let samples = (0u32..0x80)
        .filter_map(char::from_u32)
        .chain(['é', '日', '😀', '\u{7f}', '\u{2028}']);
    for c in samples {
        let text = c.to_string();
        let expected = serde_json::to_string(&text).unwrap().len() - 2;
        assert_eq!(escaped_len(c), expected, "{c:?}");
    }
}

// ── The total deadline (V-R5, #22149) ────────────────────────────────────────

/// A clock that moves only when a test moves it.
#[derive(Default)]
struct ManualClock(Mutex<Duration>);

impl ManualClock {
    fn advance(&self, by: Duration) {
        *self.0.lock().unwrap() += by;
    }
}

impl MonotonicClock for ManualClock {
    fn now(&self) -> Duration {
        *self.0.lock().unwrap()
    }
}

/// A loopback server that runs `serve` on its one connection. The port is the
/// kernel's choice (port 0), so parallel tests cannot collide.
fn serve_once(serve: impl FnOnce(TcpStream) + Send + 'static) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        if let Ok((stream, _)) = listener.accept() {
            serve(stream);
        }
    });
    address
}

fn short_deadline(total: Duration) -> Deadline {
    Deadline::after(test_clock(), total)
}

/// Drive the real TLS transport against `address` with `total` to spend.
fn tls_exchange(address: SocketAddr, total: Duration) -> (FetchError, Duration) {
    let started = Instant::now();
    let error = TlsTransport
        .exchange(
            "localhost",
            address,
            b"GET / HTTP/1.1\r\n\r\n",
            // The real per-operation limits: none of them can be what stops it.
            &Limits::default(),
            &short_deadline(total),
        )
        .err()
        .expect("a trickling server must not succeed");
    (error, started.elapsed())
}

#[test]
fn a_handshake_trickled_byte_by_byte_hits_the_total_deadline() {
    // A TLS record header promising 16 KiB of handshake, then one byte every
    // 40 ms: every read succeeds, so no per-read timeout ever fires. The server
    // gives up after 1.6 s, so an unenforced deadline fails instead of hanging.
    let address = serve_once(|mut stream| {
        let _ = stream.write_all(&[0x16, 0x03, 0x03, 0x40, 0x00]);
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(40));
            if stream.write_all(&[0x02]).is_err() {
                return;
            }
        }
    });
    let (error, took) = tls_exchange(address, Duration::from_millis(300));
    assert_eq!(error, FetchError::Timeout);
    assert!(took < Duration::from_millis(900), "{took:?}");
}

#[test]
fn a_silent_server_is_cut_off_at_the_deadline_not_the_per_read_timeout() {
    let address = serve_once(|stream| {
        std::thread::sleep(Duration::from_millis(1600));
        drop(stream);
    });
    let (error, took) = tls_exchange(address, Duration::from_millis(300));
    assert_eq!(error, FetchError::Timeout);
    assert!(took < Duration::from_millis(900), "{took:?}");
}

#[test]
fn a_spent_deadline_fails_before_connecting() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let clock = Arc::new(ManualClock::default());
    let deadline = Deadline::after(clock.clone(), Duration::from_secs(45));
    clock.advance(Duration::from_secs(45));
    let error = TlsTransport
        .exchange(
            "localhost",
            listener.local_addr().unwrap(),
            b"GET / HTTP/1.1\r\n\r\n",
            &Limits::default(),
            &deadline,
        )
        .err()
        .unwrap();
    assert_eq!(error, FetchError::Timeout);
    assert_eq!(
        listener.accept().err().map(|error| error.kind()),
        Some(std::io::ErrorKind::WouldBlock),
        "nothing may have connected"
    );
}

/// A resolver that takes 46 manual-clock seconds to answer.
struct SlowResolver(Arc<ManualClock>);

impl Resolver for SlowResolver {
    fn resolve(&self, host: &str, port: u16) -> std::io::Result<Vec<SocketAddr>> {
        self.0.advance(Duration::from_secs(46));
        routable().resolve(host, port)
    }
}

#[test]
fn a_deadline_spent_resolving_redeems_no_lease_and_sends_nothing() {
    let clock = Arc::new(ManualClock::default());
    let transport = FakeTransport::returning(OK);
    let lease = OneLease::new(b"tok-1234567890");
    let error = NetFetch::new(SlowResolver(clock.clone()), &transport, clock)
        .execute(&weather_allowlist(), &request(KEYED), Some(&lease))
        .unwrap_err();
    assert_eq!(error, FetchError::Timeout);
    assert_eq!(*lease.redeemed.borrow(), 0);
    assert!(transport.nothing_sent());
}

#[test]
fn the_declared_timeout_is_the_enforced_one() {
    let declared = tool_definition().timeout_seconds.unwrap();
    assert_eq!(declared, NET_FETCH_TIMEOUT_SECONDS);
    assert_eq!(
        Limits::default().total_timeout,
        Duration::from_secs(u64::from(declared))
    );
}
