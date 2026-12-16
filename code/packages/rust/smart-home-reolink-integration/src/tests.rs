use super::*;
use smart_home_core::{CapabilityGrant, CapabilityGrantId, PrivilegeTier};
use std::io::Cursor;
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use tls_platform::{TlsConnectionSummary, TlsError, TlsStream, TlsVersion, VerifyMode};

fn response(value: JsonValue) -> Vec<u8> {
    serde_json::to_vec(&value).unwrap()
}

fn grant(runtime: &mut SmartHomeRuntime, principal: &AgentId) {
    let _ =
        runtime
            .registry_mut()
            .upsert_capability_grant(CapabilityGrant::for_all_smart_home(
                CapabilityGrantId::trusted("grant:reolink-test"),
                principal.clone(),
                PrivilegeTier::HumanApproval,
                "test",
                1,
            ));
}

#[derive(Default)]
struct TlsCapture {
    connects: Vec<(String, SocketAddr, bool)>,
    request: Vec<u8>,
}

struct RecordingConnector {
    response: Vec<u8>,
    capture: Arc<Mutex<TlsCapture>>,
}

impl TlsConnector for RecordingConnector {
    fn connect(
        &self,
        _host: &str,
        _port: u16,
        _config: &TlsConfig,
    ) -> Result<Box<dyn TlsStream>, TlsError> {
        panic!("pinned Reolink transport must not resolve the endpoint hostname")
    }

    fn connect_addr(
        &self,
        server_name: &str,
        address: SocketAddr,
        config: &TlsConfig,
    ) -> Result<Box<dyn TlsStream>, TlsError> {
        self.capture.lock().unwrap().connects.push((
            server_name.to_string(),
            address,
            config.verify_mode == VerifyMode::Strict,
        ));
        Ok(Box::new(RecordingTlsStream {
            response: Cursor::new(self.response.clone()),
            capture: Arc::clone(&self.capture),
        }))
    }
}

struct RecordingTlsStream {
    response: Cursor<Vec<u8>>,
    capture: Arc<Mutex<TlsCapture>>,
}

impl Read for RecordingTlsStream {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.response.read(buffer)
    }
}

impl Write for RecordingTlsStream {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.capture
            .lock()
            .unwrap()
            .request
            .extend_from_slice(buffer);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl TlsStream for RecordingTlsStream {
    fn peer_certificates(&self) -> Result<Vec<Vec<u8>>, TlsError> {
        Ok(Vec::new())
    }

    fn negotiated_alpn(&self) -> Option<String> {
        Some("http/1.1".to_string())
    }

    fn negotiated_version(&self) -> TlsVersion {
        TlsVersion::Tls13
    }

    fn close_notify(&mut self) -> Result<(), TlsError> {
        Ok(())
    }

    fn summary(&self) -> TlsConnectionSummary {
        panic!("summary is not used by the Reolink transport")
    }
}

#[test]
fn reviewed_socket_pinning_keeps_canonical_tls_identity_and_strict_verification() {
    let response = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n[]".to_vec();
    let capture = Arc::new(Mutex::new(TlsCapture::default()));
    let address: SocketAddr = "192.0.2.44:443".parse().unwrap();
    let connector = RecordingConnector {
        response,
        capture: Arc::clone(&capture),
    };
    let mut transport =
        ReolinkLanTransport::new(Box::new(connector), TlsConfig::https_default())
            .with_pinned_address(address);

    assert_eq!(
        transport
            .post_json("https://camera.example/api.cgi?cmd=Login", b"[]")
            .unwrap(),
        b"[]"
    );
    let capture = capture.lock().unwrap();
    assert_eq!(
        capture.connects,
        vec![("camera.example".to_string(), address, true)]
    );
    let request = String::from_utf8_lossy(&capture.request);
    assert!(request.starts_with("POST /api.cgi?cmd=Login HTTP/1.1"));
    assert!(request.contains("Host: camera.example"));
}

#[test]
fn credentials_and_session_debug_are_redacted() {
    let credentials = ReolinkCredentials::new("admin", "secret").unwrap();
    assert_eq!(format!("{credentials:?}"), "ReolinkCredentials([REDACTED])");
    let session = ReolinkSession {
        token: Zeroizing::new("session-secret".to_string()),
        lease_seconds: 3_600,
    };
    let rendered = format!("{session:?}");
    assert!(rendered.contains("[REDACTED]"));
    assert!(!rendered.contains("session-secret"));
}

#[test]
fn api_failures_are_not_accepted_as_state() {
    let error = parse_command_response(
        "Login",
        br#"[{"cmd":"Login","code":1,"error":{"rspCode":-6,"detail":"login failed"}}]"#,
    )
    .unwrap_err();
    assert!(matches!(error, ReolinkError::Api { code: 1, .. }));
}

#[test]
fn real_http_inspection_recording_and_bounded_ptz_controls_are_verified() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let captured = Arc::new(Mutex::new(Vec::new()));
    let server_captured = Arc::clone(&captured);
    let handle = thread::spawn(move || {
        let responses = [
            json!([{"cmd":"Login","code":0,"value":{"Token":{"name":"token123","leaseTime":3600}}}]),
            json!([{"cmd":"GetDevInfo","code":0,"value":{"DevInfo":{"name":"Front NVR","model":"RLN8-410","serial":"ABC123","firmVer":"v3.5.0","hardVer":"N7MB01"}}}]),
            json!([{"cmd":"GetChannelstatus","code":0,"value":{"status":[{"channel":0,"name":"Porch","online":1,"sleep":0},{"channel":1,"name":"Garage","online":0,"sleep":0}]}}]),
            json!([{"cmd":"GetMdState","code":0,"value":{"state":1}}]),
            json!([{"cmd":"GetRecV20","code":0,"value":{"Rec":{"enable":0}}}]),
            json!([{"cmd":"GetPtzPreset","code":0,"value":{"PtzPreset":[{"enable":1,"id":2,"name":"Driveway"},{"enable":0,"id":3,"name":"Disabled"}]}}]),
            json!([{"cmd":"Logout","code":0,"value":{}}]),
            json!([{"cmd":"Login","code":0,"value":{"Token":{"name":"token456","leaseTime":3600}}}]),
            json!([{"cmd":"SetRecV20","code":0,"value":{"rspCode":200}}]),
            json!([{"cmd":"GetRecV20","code":0,"value":{"Rec":{"enable":1}}}]),
            json!([{"cmd":"Logout","code":0,"value":{}}]),
            json!([{"cmd":"Login","code":0,"value":{"Token":{"name":"token789","leaseTime":3600}}}]),
            json!([{"cmd":"PtzCtrl","code":0,"value":{"rspCode":200}}]),
            json!([{"cmd":"Logout","code":0,"value":{}}]),
            json!([{"cmd":"Login","code":0,"value":{"Token":{"name":"tokenmove","leaseTime":3600}}}]),
            json!([{"cmd":"PtzCtrl","code":0,"value":{"rspCode":200}}]),
            json!([{"cmd":"PtzCtrl","code":0,"value":{"rspCode":200}}]),
            json!([{"cmd":"Logout","code":0,"value":{}}]),
        ];
        for response_value in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut bytes = Vec::new();
            let mut buffer = [0u8; 4096];
            loop {
                let read = stream.read(&mut buffer).unwrap();
                bytes.extend_from_slice(&buffer[..read]);
                if let Some(offset) = bytes.windows(4).position(|window| window == b"\r\n\r\n")
                {
                    let head = String::from_utf8_lossy(&bytes[..offset + 4]);
                    let length = head
                        .lines()
                        .find_map(|line| line.strip_prefix("Content-Length: "))
                        .and_then(|value| value.parse::<usize>().ok())
                        .unwrap();
                    if bytes.len() >= offset + 4 + length {
                        break;
                    }
                }
            }
            server_captured.lock().unwrap().push(bytes);
            let body = response(response_value);
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            stream.write_all(&body).unwrap();
        }
    });

    let config = ReolinkConfig::new(
        BridgeId::trusted("reolink.test"),
        format!("http://{address}"),
        VaultRef::trusted("vault://reolink/test"),
    )
    .unwrap();
    let transport = ReolinkLanTransport::default().with_timeout(Duration::from_secs(1));
    let client = ReolinkClient::new(
        config,
        ReolinkCredentials::new("admin", "secret").unwrap(),
        transport,
    );
    let mut integration = ReolinkRuntimeIntegration::new(client);
    let principal = AgentId::trusted("agent:reolink-test");
    let mut runtime = SmartHomeRuntime::new();
    grant(&mut runtime, &principal);
    let installed = integration
        .inspect_and_install_authorized(&mut runtime, principal.clone(), 5_000)
        .unwrap();
    let request = RuntimeCommandToolRequest::new(
        installed.recording_entity_ids[0].clone(),
        CommandType::DeviceControl(DeviceControlCommandType::SetCameraRecording),
        Value::Bool(true),
    );
    assert!(matches!(
        integration.dispatch_command_authorized(
            &mut runtime,
            AgentId::trusted("agent:reolink-denied"),
            request.clone(),
            5_500,
        ),
        Err(ReolinkError::Runtime(_))
    ));
    let denied_move = RuntimeCommandToolRequest::new(
        installed.ptz_entity_ids[0].clone(),
        CommandType::DeviceControl(DeviceControlCommandType::MoveCameraPtz),
        Value::Object(vec![
            ("direction".to_string(), Value::Text("right".to_string())),
            ("speed".to_string(), Value::Integer(16)),
            ("duration_ms".to_string(), Value::Integer(1)),
        ]),
    );
    assert!(matches!(
        integration.dispatch_command_authorized(
            &mut runtime,
            AgentId::trusted("agent:reolink-denied"),
            denied_move,
            5_600,
        ),
        Err(ReolinkError::Runtime(_))
    ));
    let invalid_move = RuntimeCommandToolRequest::new(
        installed.ptz_entity_ids[0].clone(),
        CommandType::DeviceControl(DeviceControlCommandType::MoveCameraPtz),
        Value::Object(vec![
            ("direction".to_string(), Value::Text("left".to_string())),
            ("speed".to_string(), Value::Integer(16)),
            ("duration_ms".to_string(), Value::Integer(5_001)),
        ]),
    );
    assert!(matches!(
        integration.dispatch_command_authorized(
            &mut runtime,
            principal.clone(),
            invalid_move,
            5_750,
        ),
        Err(ReolinkError::InvalidCommandArguments { .. })
    ));
    let unknown_preset = RuntimeCommandToolRequest::new(
        installed.ptz_entity_ids[0].clone(),
        CommandType::DeviceControl(DeviceControlCommandType::RecallCameraPtzPreset),
        Value::Object(vec![
            ("preset_id".to_string(), Value::Integer(99)),
            ("speed".to_string(), Value::Integer(32)),
        ]),
    );
    assert!(matches!(
        integration.dispatch_command_authorized(
            &mut runtime,
            principal.clone(),
            unknown_preset,
            5_800,
        ),
        Err(ReolinkError::InvalidCommandArguments { .. })
    ));
    let recording_result = integration
        .dispatch_command_authorized(&mut runtime, principal.clone(), request, 6_000)
        .unwrap();
    let preset_result = integration
        .dispatch_command_authorized(
            &mut runtime,
            principal.clone(),
            RuntimeCommandToolRequest::new(
                installed.ptz_entity_ids[0].clone(),
                CommandType::DeviceControl(DeviceControlCommandType::RecallCameraPtzPreset),
                Value::Object(vec![
                    ("preset_id".to_string(), Value::Integer(2)),
                    ("speed".to_string(), Value::Integer(32)),
                ]),
            ),
            6_500,
        )
        .unwrap();
    let move_result = integration
        .dispatch_command_authorized(
            &mut runtime,
            principal,
            RuntimeCommandToolRequest::new(
                installed.ptz_entity_ids[0].clone(),
                CommandType::DeviceControl(DeviceControlCommandType::MoveCameraPtz),
                Value::Object(vec![
                    ("direction".to_string(), Value::Text("left".to_string())),
                    ("speed".to_string(), Value::Integer(16)),
                    ("duration_ms".to_string(), Value::Integer(1)),
                ]),
            ),
            7_000,
        )
        .unwrap();
    handle.join().unwrap();

    assert_eq!(installed.device_ids.len(), 2);
    assert_eq!(installed.camera_entity_ids.len(), 2);
    assert_eq!(installed.recording_entity_ids.len(), 1);
    assert_eq!(installed.ptz_entity_ids.len(), 1);
    assert_eq!(installed.motion_entity_ids.len(), 1);
    assert!(recording_result
        .message
        .as_deref()
        .is_some_and(|message| message.contains("recording enabled")));
    assert!(preset_result
        .message
        .as_deref()
        .is_some_and(|message| message.contains("preset 2")));
    assert!(move_result
        .message
        .as_deref()
        .is_some_and(|message| message.contains("bounded PTZ left")));
    assert_eq!(
        runtime
            .registry()
            .state(&installed.motion_entity_ids[0])
            .unwrap()
            .value,
        Value::Bool(true)
    );
    let camera_state = &runtime
        .registry()
        .state(&installed.recording_entity_ids[0])
        .unwrap()
        .value;
    assert!(matches!(
        camera_state,
        Value::Object(fields)
            if fields.iter().any(|(field, value)|
                field == "recording_enabled" && *value == Value::Bool(true))
    ));
    assert!(matches!(
        camera_state,
        Value::Object(fields)
            if fields.iter().any(|(field, value)|
                field == "ptz_presets"
                    && matches!(value, Value::Array(presets) if presets.len() == 1))
    ));
    let bridge = runtime.registry().bridge(&installed.bridge_id).unwrap();
    assert_eq!(
        bridge.auth_ref.as_ref().unwrap().as_str(),
        "vault://reolink/test"
    );
    let serialized_runtime = format!("{runtime:?}");
    assert!(!serialized_runtime.contains("secret"));
    assert!(!serialized_runtime.contains("token123"));

    let requests = captured.lock().unwrap();
    assert_eq!(requests.len(), 18);
    let request_text = requests
        .iter()
        .map(|request| String::from_utf8_lossy(request).to_string())
        .collect::<Vec<_>>();
    assert!(request_text[0].contains("cmd=Login"));
    assert!(request_text[0].contains("\"password\":\"secret\""));
    assert!(request_text[1].contains("cmd=GetDevInfo&token=token123"));
    assert!(request_text[3].contains("cmd=GetMdState&token=token123"));
    assert!(request_text[4].contains("cmd=GetRecV20&token=token123"));
    assert!(request_text[4].contains("\"channel\":0"));
    assert!(request_text[5].contains("cmd=GetPtzPreset&token=token123"));
    assert!(request_text[6].contains("cmd=Logout&token=token123"));
    assert!(request_text[8].contains("cmd=SetRecV20&token=token456"));
    assert!(request_text[8].contains("\"Rec\":{\"channel\":0,\"enable\":1}"));
    assert!(request_text[9].contains("cmd=GetRecV20&token=token456"));
    assert!(request_text[10].contains("cmd=Logout&token=token456"));
    assert!(request_text[12].contains("cmd=PtzCtrl&token=token789"));
    assert!(request_text[12].contains("\"channel\":0,\"id\":2,\"op\":\"ToPos\",\"speed\":32"));
    assert!(request_text[13].contains("cmd=Logout&token=token789"));
    assert!(request_text[15].contains("cmd=PtzCtrl&token=tokenmove"));
    assert!(request_text[15].contains("\"channel\":0,\"op\":\"Left\",\"speed\":16"));
    assert!(request_text[16].contains("cmd=PtzCtrl&token=tokenmove"));
    assert!(request_text[16].contains("\"channel\":0,\"op\":\"Stop\",\"speed\":16"));
    assert!(request_text[17].contains("cmd=Logout&token=tokenmove"));
}

#[derive(Debug)]
struct CountingTransport {
    calls: Arc<AtomicUsize>,
}

impl ReolinkTransport for CountingTransport {
    fn post_json(&mut self, _endpoint: &str, _body: &[u8]) -> Result<Vec<u8>, ReolinkError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(Vec::new())
    }
}

#[test]
fn denied_read_reaches_no_transport_or_credentials() {
    let calls = Arc::new(AtomicUsize::new(0));
    let config = ReolinkConfig::new(
        BridgeId::trusted("reolink.denied"),
        "http://127.0.0.1",
        VaultRef::trusted("vault://reolink/denied"),
    )
    .unwrap();
    let client = ReolinkClient::new(
        config,
        ReolinkCredentials::new("admin", "secret").unwrap(),
        CountingTransport {
            calls: Arc::clone(&calls),
        },
    );
    let mut integration = ReolinkRuntimeIntegration::new(client);
    let error = integration
        .inspect_and_install_authorized(
            &mut SmartHomeRuntime::new(),
            AgentId::trusted("agent:denied"),
            5_000,
        )
        .unwrap_err();
    assert!(matches!(error, ReolinkError::Runtime(_)));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn authenticated_snapshot_becomes_paired_manual_discovery() {
    let config = ReolinkConfig::new(
        BridgeId::trusted("reolink.discovery"),
        "https://192.0.2.10",
        VaultRef::trusted("vault://reolink/discovery"),
    )
    .unwrap();
    let snapshot = ReolinkSnapshot {
        device: ReolinkDeviceInformation {
            name: "NVR".to_string(),
            model: "RLN8-410".to_string(),
            serial: "ABC123".to_string(),
            exact_type: Some("NVR".to_string()),
            firmware_version: Some("v3".to_string()),
            hardware_version: None,
        },
        channels: vec![ReolinkChannelStatus {
            channel: 0,
            name: "Porch".to_string(),
            model: Some("RLC-520A".to_string()),
            online: true,
            sleeping: false,
            snapshot_supported: Some(true),
            motion: Some(false),
            recording_enabled: Some(true),
            ptz_presets: None,
        }],
    };
    let record = discovery_record(&config, &snapshot, 9_000).unwrap();
    assert_eq!(record.source, DiscoverySource::Manual);
    assert_eq!(record.confidence, DiscoveryConfidence::Paired);
    assert_eq!(record.pairing_requirement, PairingRequirement::Credentials);
    assert_eq!(record.native_bridge_id, "abc123");
}

#[test]
fn documented_snapshot_capability_is_limited_to_awake_online_rlc_channels() {
    let channel = ReolinkChannelStatus {
        channel: 0,
        name: "Porch".to_string(),
        model: None,
        online: true,
        sleeping: false,
        snapshot_supported: None,
        motion: None,
        recording_enabled: None,
        ptz_presets: None,
    };
    assert!(supports_documented_jpeg_snapshot("RLC-520A", &channel));

    let mut offline = channel.clone();
    offline.online = false;
    assert!(!supports_documented_jpeg_snapshot("RLC-520A", &offline));

    let mut sleeping = channel.clone();
    sleeping.sleeping = true;
    assert!(!supports_documented_jpeg_snapshot("RLC-520A", &sleeping));
    assert!(!supports_documented_jpeg_snapshot("RLN8-410", &channel));
    assert!(!supports_documented_jpeg_snapshot("E1 Pro", &channel));

    let mut nvr_channel = channel.clone();
    nvr_channel.model = Some("RLC-810A".to_string());
    nvr_channel.snapshot_supported = Some(true);
    assert!(supports_documented_jpeg_snapshot("RLN8-410", &nvr_channel));
    nvr_channel.snapshot_supported = Some(false);
    assert!(!supports_documented_jpeg_snapshot("RLN8-410", &nvr_channel));
}

#[test]
fn documented_channel_abilities_are_indexed_and_version_gated() {
    let abilities = parse_channel_snapshot_abilities(&json!({
        "Ability": {
            "abilityChn": [
                {"snap": {"permit": 6, "ver": 1}},
                {"snap": {"permit": 0, "ver": 1}},
                {}
            ]
        }
    }))
    .unwrap();
    assert_eq!(abilities, vec![Some(true), Some(false), None]);
}
