use super::*;
use smart_home_core::{CapabilityGrant, CapabilityGrantId, PrivilegeTier};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

const DEVICE_INFO: &str = r#"{"apiVersion":"1.0","context":"smart-home","data":{"propertyList":{"Brand":"AXIS","ProdFullName":"AXIS Q1785-LE Network Camera","ProdNbr":"Q1785-LE","ProdType":"Network Camera","SerialNumber":"ACCC8EAF8C30","Version":"12.1.0"}}}"#;
const API_LIST: &str = r#"{"apiVersion":"1.0","context":"smart-home","data":{"apiList":[{"id":"systemready","version":"1.0","status":"released"},{"id":"basic-device-info","version":"1.2","status":"released"}]}}"#;
const EVENT_API_LIST: &str = r#"{"apiVersion":"1.0","context":"smart-home","data":{"apiList":[{"id":"event-streaming-over-websocket","version":"1.0","status":"released"},{"id":"basic-device-info","version":"1.2","status":"released"}]}}"#;
const PTZ_API_LIST: &str = r#"{"apiVersion":"1.0","context":"smart-home","data":{"apiList":[{"id":"ptz-control","version":"1.0","status":"released"},{"id":"basic-device-info","version":"1.2","status":"released"}]}}"#;
const VIDEO_CAPABILITY: &str = "root.Properties.API.HTTP.Version=3\nroot.Properties.Image.Format=jpeg,mjpeg,h264\nroot.Image.NbrOfConfigs=1\nroot.Image.I0.Enabled=yes\n";

fn response(body: &str) -> Vec<u8> {
    format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes()
}

fn text_response(body: &str) -> Vec<u8> {
    format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes()
}

fn queue_response(body: &str) -> Vec<u8> {
    format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nSet-Cookie: ptz=lease-token; Path=/\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes()
}

fn auth_challenge(value: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: {value}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
    .into_bytes()
}

fn request_header<'a>(request: &'a str, name: &str) -> Option<&'a str> {
    request.lines().find_map(|line| {
        let (candidate, value) = line.split_once(':')?;
        candidate.eq_ignore_ascii_case(name).then_some(value.trim())
    })
}

fn quoted_directive<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    let marker = format!("{name}=\"");
    let start = header.find(&marker)? + marker.len();
    let end = header[start..].find('\"')? + start;
    Some(&header[start..end])
}

fn start_server(
    payloads: Vec<Vec<u8>>,
) -> (u16, Arc<Mutex<Vec<String>>>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&requests);
    let handle = thread::spawn(move || {
        for payload in payloads {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut bytes = Vec::new();
            let mut buffer = [0u8; 4096];
            loop {
                let read = stream.read(&mut buffer).unwrap();
                if read == 0 {
                    break;
                }
                bytes.extend_from_slice(&buffer[..read]);
                let header_end = bytes.windows(4).position(|window| window == b"\r\n\r\n");
                if let Some(header_end) = header_end {
                    let head = String::from_utf8_lossy(&bytes[..header_end]);
                    let length = head
                        .lines()
                        .find_map(|line| line.strip_prefix("Content-Length: "))
                        .and_then(|value| value.parse::<usize>().ok())
                        .unwrap_or(0);
                    if bytes.len() >= header_end + 4 + length {
                        break;
                    }
                }
            }
            captured
                .lock()
                .unwrap()
                .push(String::from_utf8(bytes).unwrap());
            stream.write_all(&payload).unwrap();
        }
    });
    (port, requests, handle)
}

fn config(port: u16) -> AxisConfig {
    AxisConfig::new(
        BridgeId::trusted("axis.test"),
        format!("http://127.0.0.1:{port}"),
        VaultRef::trusted("vault://axis/test"),
    )
    .unwrap()
}

fn credentials() -> AxisCredentials {
    AxisCredentials::new("root", "secret").unwrap()
}

fn grant(runtime: &mut SmartHomeRuntime, principal: &AgentId) {
    let _ = runtime.registry_mut().upsert_capability_grant(
        CapabilityGrant::for_all_smart_home(
            CapabilityGrantId::trusted("grant:axis-test"),
            principal.clone(),
            PrivilegeTier::LowRisk,
            "test",
            1_000,
        )
        .with_expiry(20_000),
    );
}

fn command_grant(runtime: &mut SmartHomeRuntime, principal: &AgentId) {
    let _ = runtime.registry_mut().upsert_capability_grant(
        CapabilityGrant::for_all_smart_home(
            CapabilityGrantId::trusted("grant:axis-command-test"),
            principal.clone(),
            PrivilegeTier::HumanApproval,
            "test",
            1_000,
        )
        .with_expiry(20_000),
    );
}

#[test]
fn documented_axis_mdns_services_become_credential_candidates() {
    for service_type in [VIDEO_MDNS_SERVICE_TYPE, NVR_MDNS_SERVICE_TYPE] {
        let advertisement = MdnsAdvertisement::new(
            service_type,
            "AXIS Q1785-LE - ACCC8EAF8C30",
            "axis-accc8eaf8c30.local",
            443,
            1_000,
        )
        .unwrap()
        .with_address("192.0.2.25")
        .unwrap()
        .with_txt("macaddress", "ACCC8EAF8C30")
        .unwrap();
        let record = discovery_record(&advertisement).unwrap();
        assert_eq!(record.native_bridge_id, "accc8eaf8c30");
        assert_eq!(record.address.as_deref(), Some("https://192.0.2.25:443"));
        assert_eq!(record.confidence, DiscoveryConfidence::Candidate);
        assert_eq!(record.pairing_requirement, PairingRequirement::Credentials);
    }

    let advertisement = MdnsAdvertisement::new(
        VIDEO_MDNS_SERVICE_TYPE,
        "AXIS Q1785-LE - ACCC8EAF8C30",
        "axis-accc8eaf8c30.local",
        443,
        1_000,
    )
    .unwrap();
    assert_eq!(
        discovery_record(&advertisement).unwrap().native_bridge_id,
        "accc8eaf8c30"
    );
}

#[test]
fn config_requires_https_outside_loopback_and_rejects_url_credentials() {
    assert!(AxisConfig::new(
        BridgeId::trusted("axis.insecure"),
        "http://192.0.2.25",
        VaultRef::trusted("vault://axis/test")
    )
    .is_err());
    assert!(AxisConfig::new(
        BridgeId::trusted("axis.userinfo"),
        "https://root:secret@axis.local",
        VaultRef::trusted("vault://axis/test")
    )
    .is_err());
    assert!(AxisConfig::new(
        BridgeId::trusted("axis.secure"),
        "https://axis.local",
        VaultRef::trusted("vault://axis/test")
    )
    .is_ok());
}

#[test]
fn response_debug_redacts_transport_only_queue_cookie() {
    let response = AxisHttpResponse::with_session_cookie(Vec::new(), "ptz=secret").unwrap();
    let debug = format!("{response:?}");
    assert!(debug.contains("[REDACTED]"));
    assert!(!debug.contains("secret"));
}

#[test]
fn challenge_selection_prefers_supported_sha256_digest() {
    let headers = vec![
        Header {
            name: "WWW-Authenticate".to_string(),
            value: r#"Basic realm="AXIS""#.to_string(),
        },
        Header {
            name: "WWW-Authenticate".to_string(),
            value: r#"Digest realm="AXIS", nonce="md5", algorithm=MD5, qop="auth""#.to_string(),
        },
        Header {
            name: "WWW-Authenticate".to_string(),
            value: r#"Digest realm="AXIS", nonce="sha", algorithm=SHA-256, qop="auth""#
                .to_string(),
        },
    ];
    let state = select_auth_state(&headers).unwrap();
    assert!(matches!(
        state,
        AxisAuthState::Digest { challenge, nonce_count: 0 }
            if challenge.algorithm() == http_digest_auth::DigestAlgorithm::Sha256
    ));
}

#[test]
fn waiting_queue_request_is_dropped_before_control_is_rejected() {
    let waiting = r#"<a name="2"></a><a name="8"></a><a name="30"></a>"#;
    let (port, requests, handle) = start_server(vec![
        auth_challenge(r#"Basic realm="AXIS""#),
        queue_response(waiting),
        text_response(""),
    ]);
    let mut client =
        AxisClient::new(config(port), credentials(), AxisLanTransport::default()).unwrap();
    assert!(matches!(
        client.recall_ptz_preset(1, 3, 50, AxisPtzQueueMode::Required),
        Err(AxisError::PtzQueueUnavailable)
    ));
    handle.join().unwrap();
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(request_header(&requests[0], "Authorization").is_none());
    assert!(requests[2].contains("control=drop&camera=1"));
    assert!(requests[2].contains("Cookie: ptz=lease-token"));
}

#[test]
fn real_http_inspection_installs_confirmed_axis_camera() {
    let digest_value = r#"Digest realm="AXIS", nonce="server-nonce", algorithm=SHA-256, qop="auth", opaque="axis-opaque""#;
    let stale_digest_value = r#"Digest realm="AXIS", nonce="fresh-nonce", algorithm=SHA-256, qop="auth", opaque="axis-opaque", stale=true"#;
    let (port, requests, handle) = start_server(vec![
        auth_challenge(digest_value),
        response(DEVICE_INFO),
        auth_challenge(stale_digest_value),
        response(API_LIST),
        text_response(VIDEO_CAPABILITY),
    ]);
    let client =
        AxisClient::new(config(port), credentials(), AxisLanTransport::default()).unwrap();
    let mut integration = AxisRuntimeIntegration::new(client);
    let principal = AgentId::trusted("agent:axis-read");
    let mut runtime = SmartHomeRuntime::new();
    grant(&mut runtime, &principal);
    let installed = integration
        .inspect_and_install_authorized(&mut runtime, principal, 5_000)
        .unwrap();
    handle.join().unwrap();

    let device = runtime.registry().device(&installed.device_id).unwrap();
    assert_eq!(device.manufacturer, "AXIS");
    assert_eq!(device.model, "Q1785-LE");
    assert_eq!(device.serial.as_deref(), Some("ACCC8EAF8C30"));
    let camera = runtime
        .registry()
        .entity(&installed.camera_entity_id)
        .unwrap();
    assert_eq!(camera.kind, EntityKind::Camera);
    assert_eq!(
        camera.state.as_ref().unwrap().confidence,
        StateConfidence::Confirmed
    );
    assert!(
        camera
            .capabilities
            .iter()
            .any(|capability| capability.capability_id
                == CapabilityId::trusted("camera.snapshot"))
    );
    let bridge = runtime.registry().bridge(&installed.bridge_id).unwrap();
    assert_eq!(
        bridge.auth_ref.as_ref().unwrap().as_str(),
        "vault://axis/test"
    );

    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 5);
    assert!(requests[0].contains(&format!("POST {BASIC_DEVICE_INFO_PATH} HTTP/1.1")));
    assert!(request_header(&requests[0], "Authorization").is_none());
    assert!(requests[1].contains(&format!("POST {BASIC_DEVICE_INFO_PATH} HTTP/1.1")));
    assert!(requests[2].contains(&format!("POST {API_DISCOVERY_PATH} HTTP/1.1")));
    assert!(requests[3].contains(&format!("POST {API_DISCOVERY_PATH} HTTP/1.1")));
    assert!(requests[4].contains(&format!("GET {VIDEO_CAPABILITY_PATH} HTTP/1.1")));
    let challenge = DigestChallenge::parse(digest_value).unwrap();
    for (request, uri, nonce_count) in [
        (&requests[1], BASIC_DEVICE_INFO_PATH, 1),
        (&requests[2], API_DISCOVERY_PATH, 2),
    ] {
        let authorization = request_header(request, "Authorization").unwrap();
        let client_nonce = quoted_directive(authorization, "cnonce").unwrap();
        let expected = challenge
            .authorization("root", "secret", "POST", uri, client_nonce, nonce_count)
            .unwrap();
        assert_eq!(authorization, expected.as_str());
    }
    let stale_challenge = DigestChallenge::parse(stale_digest_value).unwrap();
    let authorization = request_header(&requests[3], "Authorization").unwrap();
    let client_nonce = quoted_directive(authorization, "cnonce").unwrap();
    let expected = stale_challenge
        .authorization(
            "root",
            "secret",
            "POST",
            API_DISCOVERY_PATH,
            client_nonce,
            1,
        )
        .unwrap();
    assert_eq!(authorization, expected.as_str());
    let authorization = request_header(&requests[4], "Authorization").unwrap();
    let client_nonce = quoted_directive(authorization, "cnonce").unwrap();
    let expected = stale_challenge
        .authorization(
            "root",
            "secret",
            "GET",
            VIDEO_CAPABILITY_PATH,
            client_nonce,
            2,
        )
        .unwrap();
    assert_eq!(authorization, expected.as_str());
    assert!(requests.iter().all(|request| !request.contains("vault://")));
    assert!(requests.iter().all(|request| !request.contains("secret")));
}

#[test]
fn real_http_ptz_probe_queue_recall_and_bounded_move_are_exact() {
    let queue_granted = r#"<a name="1"></a><a name="0"></a><a name="30"></a>"#;
    let (port, requests, handle) = start_server(vec![
        auth_challenge(r#"Basic realm="AXIS""#),
        response(DEVICE_INFO),
        response(PTZ_API_LIST),
        text_response(VIDEO_CAPABILITY),
        text_response("continuouspantiltmove=-100..100,-100..100\ngotoserverpresetno=integer\nspeed=integer\nquery=position\n"),
        text_response("pan=12.5\ntilt=-3.0\nzoom=2200\n"),
        text_response("Preset Positions for camera 1\npresetposno1=Home\npresetposno3=Driveway\n"),
        text_response("root.PTZ.Various.V1.CtlQueueing=yes\n"),
        queue_response(queue_granted),
        text_response(""),
        text_response(""),
        queue_response(queue_granted),
        text_response(""),
        text_response(""),
        text_response(""),
    ]);
    let client =
        AxisClient::new(config(port), credentials(), AxisLanTransport::default()).unwrap();
    let mut integration = AxisRuntimeIntegration::new(client);
    let principal = AgentId::trusted("agent:axis-ptz");
    let mut runtime = SmartHomeRuntime::new();
    grant(&mut runtime, &principal);
    command_grant(&mut runtime, &principal);
    let installed = integration
        .inspect_and_install_authorized(&mut runtime, principal.clone(), 5_000)
        .unwrap();
    let camera = runtime
        .registry()
        .entity(&installed.camera_entity_id)
        .unwrap();
    assert!(camera
        .capabilities
        .iter()
        .any(|capability| capability.capability_id == CapabilityId::trusted("camera.ptz")));

    let denied = RuntimeCommandToolRequest::new(
        installed.camera_entity_id.clone(),
        CommandType::DeviceControl(DeviceControlCommandType::MoveCameraPtz),
        Value::Object(vec![
            ("direction".to_string(), Value::Text("right".to_string())),
            ("speed".to_string(), Value::Integer(25)),
            ("duration_ms".to_string(), Value::Integer(1)),
        ]),
    );
    assert!(matches!(
        integration.dispatch_command_authorized(
            &mut runtime,
            AgentId::trusted("agent:axis-denied"),
            denied,
            5_500,
        ),
        Err(AxisError::Runtime(_))
    ));
    let invalid = RuntimeCommandToolRequest::new(
        installed.camera_entity_id.clone(),
        CommandType::DeviceControl(DeviceControlCommandType::RecallCameraPtzPreset),
        Value::Object(vec![
            ("preset_id".to_string(), Value::Integer(99)),
            ("speed".to_string(), Value::Integer(50)),
        ]),
    );
    assert!(matches!(
        integration.dispatch_command_authorized(
            &mut runtime,
            principal.clone(),
            invalid,
            5_600,
        ),
        Err(AxisError::InvalidCommandArguments { .. })
    ));
    let preset = integration
        .dispatch_command_authorized(
            &mut runtime,
            principal.clone(),
            RuntimeCommandToolRequest::new(
                installed.camera_entity_id.clone(),
                CommandType::DeviceControl(DeviceControlCommandType::RecallCameraPtzPreset),
                Value::Object(vec![
                    ("preset_id".to_string(), Value::Integer(3)),
                    ("speed".to_string(), Value::Integer(50)),
                ]),
            ),
            6_000,
        )
        .unwrap();
    let movement = integration
        .dispatch_command_authorized(
            &mut runtime,
            principal,
            RuntimeCommandToolRequest::new(
                installed.camera_entity_id.clone(),
                CommandType::DeviceControl(DeviceControlCommandType::MoveCameraPtz),
                Value::Object(vec![
                    ("direction".to_string(), Value::Text("left".to_string())),
                    ("speed".to_string(), Value::Integer(25)),
                    ("duration_ms".to_string(), Value::Integer(1)),
                ]),
            ),
            7_000,
        )
        .unwrap();
    handle.join().unwrap();

    assert!(preset
        .message
        .as_deref()
        .is_some_and(|message| message.contains("preset 3")));
    assert!(movement
        .message
        .as_deref()
        .is_some_and(|message| message.contains("bounded PTZ left")));
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 15);
    assert!(request_header(&requests[0], "Authorization").is_none());
    assert!(requests[3].contains(&format!("GET {VIDEO_CAPABILITY_PATH} HTTP/1.1")));
    assert!(requests[4].starts_with(&format!("GET {PTZ_CONTROL_PATH}?info=1&camera=1 ")));
    assert!(requests[7].contains("group=PTZ.Various.V1.CtlQueueing"));
    assert!(requests[8].contains("control=request&camera=1"));
    assert!(requests[9].contains("gotoserverpresetno=3&speed=50&camera=1"));
    assert!(requests[9].contains("Cookie: ptz=lease-token"));
    assert!(requests[10].contains("control=drop&camera=1"));
    assert!(requests[12].contains("continuouspantiltmove=-25,0&camera=1"));
    assert!(requests[13].contains("continuouspantiltmove=0,0&camera=1"));
    assert!(requests[14].contains("control=drop&camera=1"));
    assert!(requests
        .iter()
        .skip(1)
        .all(|request| request.contains("Authorization: Basic cm9vdDpzZWNyZXQ=")));
    assert!(requests.iter().all(|request| !request.contains("vault://")));
}

#[derive(Debug)]
struct CountingTransport(Arc<AtomicUsize>);

impl AxisTransport for CountingTransport {
    fn execute(
        &mut self,
        _plan: &LocalHttpRequestPlan,
        _credentials: &AxisCredentials,
        _session_cookie: Option<&str>,
    ) -> Result<AxisHttpResponse, AxisError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(AxisHttpResponse::new(Vec::new()))
    }
}

#[test]
fn denied_read_reaches_no_transport_or_credentials() {
    let calls = Arc::new(AtomicUsize::new(0));
    let client = AxisClient::new(
        AxisConfig::new(
            BridgeId::trusted("axis.denied"),
            "http://127.0.0.1",
            VaultRef::trusted("vault://axis/denied"),
        )
        .unwrap(),
        credentials(),
        CountingTransport(Arc::clone(&calls)),
    )
    .unwrap();
    let mut integration = AxisRuntimeIntegration::new(client);
    assert!(matches!(
        integration.inspect_and_install_authorized(
            &mut SmartHomeRuntime::new(),
            AgentId::trusted("agent:denied"),
            5_000,
        ),
        Err(AxisError::Runtime(_))
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn parser_sorts_api_inventory() {
    let properties: JsonValue = serde_json::from_str(DEVICE_INFO).unwrap();
    let apis: JsonValue = serde_json::from_str(API_LIST).unwrap();
    let snapshot = parse_snapshot(&properties, &apis).unwrap();
    assert_eq!(snapshot.device.product_number, "Q1785-LE");
    assert_eq!(snapshot.apis[0].id, "basic-device-info");
    assert_eq!(snapshot.apis[1].id, "systemready");
}

#[test]
fn video_probe_requires_http_v3_jpeg_and_enabled_channel_one() {
    let supported = parse_video_snapshot(VIDEO_CAPABILITY).unwrap().unwrap();
    assert!(supported.supports_jpeg_snapshot());

    let disabled = parse_video_snapshot(
        "Properties.API.HTTP.Version=3\nProperties.Image.Format=jpeg\nImage.NbrOfConfigs=1\nImage.I0.Enabled=no\n",
    )
    .unwrap()
    .unwrap();
    assert!(!disabled.supports_jpeg_snapshot());
    assert!(parse_video_snapshot("Properties.API.HTTP.Version=3\n")
        .unwrap()
        .is_none());
}

#[test]
fn client_rejects_vapix_errors() {
    let (port, _requests, handle) = start_server(vec![
        auth_challenge(r#"Basic realm="AXIS""#),
        response(r#"{"apiVersion":"1.0","error":{"code":1000,"message":"bad input"}}"#),
    ]);
    let mut client =
        AxisClient::new(config(port), credentials(), AxisLanTransport::default()).unwrap();
    assert!(matches!(
        client.inspect(),
        Err(AxisError::Api { code: 1000, message }) if message == "bad input"
    ));
    handle.join().unwrap();
}

#[test]
fn response_bounds_are_enforced() {
    assert!(matches!(
        decode_http_response(&response("{}"), 1),
        Err(AxisError::ResponseTooLarge { limit: 1 })
    ));
}

#[test]
fn event_parser_accepts_only_the_fixed_system_ready_shape() {
    let event = parse_system_ready_event(
        r#"{"apiVersion":"1.0","method":"events:notify","params":{"notification":{"timestamp":1639385866198,"topic":"tns1:Device/tnsaxis:Status/tnsaxis:SystemReady","message":{"source":{},"key":{},"data":{"ready":"1"}}}}}"#,
    )
    .unwrap();
    assert_eq!(event.timestamp_ms, Some(1_639_385_866_198));
    assert!(event.ready);

    for invalid in [
        r#"{"apiVersion":"1.0","method":"events:notify","params":{"notification":{"topic":"tns1:Device/tnsaxis:IO/VirtualPort","message":{"source":{},"key":{},"data":{"ready":"1"}}}}}"#,
        r#"{"apiVersion":"1.0","method":"events:notify","params":{"notification":{"topic":"tns1:Device/tnsaxis:Status/tnsaxis:SystemReady","message":{"source":{},"key":{},"data":{"ready":"maybe"}}}}}"#,
        r#"{"apiVersion":"1.0","method":"events:notify","params":{"notification":{"topic":"tns1:Device/tnsaxis:Status/tnsaxis:SystemReady","message":{"source":{},"key":{},"data":{"ready":"1","extra":"secret"}}}}}"#,
    ] {
        assert!(matches!(
            parse_system_ready_event(invalid),
            Err(AxisError::WebSocket(_))
        ));
    }
}

#[derive(Debug)]
struct TokenTransport(Arc<AtomicUsize>);

impl AxisTransport for TokenTransport {
    fn execute(
        &mut self,
        plan: &LocalHttpRequestPlan,
        _credentials: &AxisCredentials,
        _session_cookie: Option<&str>,
    ) -> Result<AxisHttpResponse, AxisError> {
        assert!(plan.url.ends_with(WEBSOCKET_SESSION_PATH));
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(AxisHttpResponse::new(b"short-lived-token\n".to_vec()))
    }
}

struct FakeEventConnector {
    calls: Arc<AtomicUsize>,
    lifecycle: Arc<Mutex<Vec<&'static str>>>,
}

struct FakeEventSession {
    lifecycle: Arc<Mutex<Vec<&'static str>>>,
}

impl AxisEventConnector for FakeEventConnector {
    type Session = FakeEventSession;

    fn connect(
        &mut self,
        config: &AxisConfig,
        token: &AxisWebSocketSessionToken,
    ) -> Result<Self::Session, AxisError> {
        assert_eq!(config.bridge_id, BridgeId::trusted("axis.event-test"));
        assert_eq!(token.expose(), "short-lived-token");
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.lifecycle.lock().unwrap().push("connect");
        Ok(FakeEventSession {
            lifecycle: Arc::clone(&self.lifecycle),
        })
    }
}

impl AxisEventSession for FakeEventSession {
    fn configure_system_ready(&mut self) -> Result<(), AxisError> {
        self.lifecycle.lock().unwrap().push("configure");
        Ok(())
    }

    fn read_system_ready(&mut self) -> Result<AxisSystemReadyEvent, AxisError> {
        self.lifecycle.lock().unwrap().push("read");
        Ok(AxisSystemReadyEvent {
            timestamp_ms: Some(7_500),
            ready: true,
        })
    }

    fn close(&mut self) -> Result<(), AxisError> {
        self.lifecycle.lock().unwrap().push("close");
        Ok(())
    }
}

fn event_client(calls: Arc<AtomicUsize>) -> AxisClient<TokenTransport> {
    AxisClient::new(
        AxisConfig::new(
            BridgeId::trusted("axis.event-test"),
            "http://127.0.0.1",
            VaultRef::trusted("vault://axis/event-test"),
        )
        .unwrap(),
        credentials(),
        TokenTransport(calls),
    )
    .unwrap()
}

#[test]
fn supervised_event_sample_authorizes_before_io_and_normalizes_state() {
    let transport_calls = Arc::new(AtomicUsize::new(0));
    let connector_calls = Arc::new(AtomicUsize::new(0));
    let lifecycle = Arc::new(Mutex::new(Vec::new()));
    let connector = FakeEventConnector {
        calls: Arc::clone(&connector_calls),
        lifecycle: Arc::clone(&lifecycle),
    };
    let mut supervisor = AxisEventStreamSupervisor::new(
        event_client(Arc::clone(&transport_calls)),
        connector,
        1_000,
    );
    let mut runtime = SmartHomeRuntime::new();
    let snapshot = parse_snapshot(
        &serde_json::from_str(DEVICE_INFO).unwrap(),
        &serde_json::from_str(EVENT_API_LIST).unwrap(),
    )
    .unwrap();
    let installed =
        install_snapshot(&mut runtime, supervisor.client.config(), &snapshot, 2_000).unwrap();

    assert!(matches!(
        supervisor.sample_one_authorized(
            &mut runtime,
            AgentId::trusted("agent:axis-event-denied"),
            &installed,
            7_000,
        ),
        Err(AxisError::Runtime(_))
    ));
    assert_eq!(transport_calls.load(Ordering::SeqCst), 0);
    assert_eq!(connector_calls.load(Ordering::SeqCst), 0);

    let principal = AgentId::trusted("agent:axis-event");
    grant(&mut runtime, &principal);
    let sampled = supervisor
        .sample_one_authorized(&mut runtime, principal, &installed, 8_000)
        .unwrap();
    assert!(sampled.event.ready);
    assert_eq!(transport_calls.load(Ordering::SeqCst), 1);
    assert_eq!(connector_calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        *lifecycle.lock().unwrap(),
        vec!["connect", "configure", "read", "close"]
    );
    assert_eq!(supervisor.stream_state().checkpoint(), sampled.checkpoint);
    let state = runtime
        .registry()
        .entity(&installed.camera_entity_id)
        .unwrap()
        .state
        .as_ref()
        .unwrap();
    assert_eq!(state.source, StateSource::EventStream);
    assert_eq!(state.expires_at_ms, Some(128_000));
    assert_eq!(
        object_field(&state.value, "system_ready"),
        Some(&Value::Bool(true))
    );
}

#[test]
fn websocket_session_tokens_are_redacted_and_url_safe() {
    let token = AxisWebSocketSessionToken::parse(b"token-123\n").unwrap();
    assert_eq!(
        format!("{token:?}"),
        "AxisWebSocketSessionToken([REDACTED])"
    );
    assert!(matches!(
        AxisWebSocketSessionToken::parse(b"token&sources=other"),
        Err(AxisError::Authentication(_))
    ));
}

#[test]
fn loopback_websocket_connector_uses_exact_target_configures_reads_and_closes() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut request = Vec::new();
        let mut buffer = [0_u8; 4096];
        while !request.windows(4).any(|window| window == b"\r\n\r\n") {
            let read = stream.read(&mut buffer).unwrap();
            request.extend_from_slice(&buffer[..read]);
        }
        let request = String::from_utf8(request).unwrap();
        assert!(request.starts_with(
            "GET /vapix/ws-data-stream?wssession=wire-token&sources=events HTTP/1.1\r\n"
        ));
        assert!(!request.contains("Sec-WebSocket-Extensions"));
        let key = request_header(&request, "Sec-WebSocket-Key").unwrap();
        let accept = websocket_core::derive_accept(key);
        stream
            .write_all(
                format!(
                    "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
                )
                .as_bytes(),
            )
            .unwrap();

        let mut decoder = FrameDecoder::new(EndpointRole::Server, 64 * 1024);
        let mut assembler = MessageAssembler::new(64 * 1024);
        let configure = loop {
            let read = stream.read(&mut buffer).unwrap();
            let mut found = None;
            for frame in decoder.push(&buffer[..read]).unwrap() {
                if let Some(MessageEvent::Text(text)) = assembler.push(frame).unwrap() {
                    found = Some(text);
                }
            }
            if let Some(text) = found {
                break text;
            }
        };
        let configure: JsonValue = serde_json::from_str(&configure).unwrap();
        assert_eq!(
            configure.pointer("/method").and_then(JsonValue::as_str),
            Some("events:configure")
        );
        assert_eq!(
            configure
                .pointer("/params/eventFilterList/0/topicFilter")
                .and_then(JsonValue::as_str),
            Some(SYSTEM_READY_TOPIC)
        );
        let ack = Frame::text(
            r#"{"apiVersion":"1.0","context":"smart-home-system-ready","method":"events:configure","data":{}}"#,
        );
        let event = Frame::text(
            r#"{"apiVersion":"1.0","method":"events:notify","params":{"notification":{"timestamp":9000,"topic":"tns1:Device/tnsaxis:Status/tnsaxis:SystemReady","message":{"source":{},"key":{},"data":{"ready":"1"}}}}}"#,
        );
        let mut outbound = encode_frame(EndpointRole::Server, &ack, None).unwrap();
        outbound.extend_from_slice(&encode_frame(EndpointRole::Server, &event, None).unwrap());
        stream.write_all(&outbound).unwrap();

        let mut close_decoder = FrameDecoder::new(EndpointRole::Server, 256);
        loop {
            let read = stream.read(&mut buffer).unwrap();
            let frames = close_decoder.push(&buffer[..read]).unwrap();
            if frames
                .iter()
                .any(|frame| frame.opcode() == websocket_core::Opcode::Close)
            {
                break;
            }
        }
    });

    let config = config(port);
    let token = AxisWebSocketSessionToken::parse(b"wire-token").unwrap();
    let mut connector = AxisWebSocketConnector::default();
    let mut session = connector.connect(&config, &token).unwrap();
    session.configure_system_ready().unwrap();
    let event = session.read_system_ready().unwrap();
    assert_eq!(event.timestamp_ms, Some(9_000));
    assert!(event.ready);
    session.close().unwrap();
    handle.join().unwrap();
}
