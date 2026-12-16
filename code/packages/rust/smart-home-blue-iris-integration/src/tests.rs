use super::*;
use smart_home_core::{CapabilityGrant, CapabilityGrantId, PrivilegeTier};
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

fn credentials() -> BlueIrisCredentials {
    BlueIrisCredentials::new("operator", "secret").unwrap()
}

fn config(port: u16) -> BlueIrisConfig {
    BlueIrisConfig::new(
        BridgeId::trusted("blue-iris.test"),
        format!("http://127.0.0.1:{port}"),
        VaultRef::trusted("vault://blue-iris/test"),
    )
    .unwrap()
}

fn snapshot() -> BlueIrisSnapshot {
    BlueIrisSnapshot {
        server: BlueIrisServer {
            name: "Home NVR".to_string(),
            version: "6.0.9.8".to_string(),
            admin: false,
            ptz_allowed: true,
            clip_create_allowed: false,
            timezone_minutes: Some(420),
        },
        cameras: vec![BlueIrisCamera {
            short_name: "front".to_string(),
            name: "Front Door".to_string(),
            number: Some(1),
            enabled: true,
            online: true,
            no_signal: false,
            paused: false,
            motion: true,
            triggered: false,
            alerting: false,
            recording: true,
            manual_recording: false,
            ptz: false,
            audio: true,
            hidden: false,
        }],
    }
}

fn commandable_snapshot() -> BlueIrisSnapshot {
    let mut snapshot = snapshot();
    snapshot.server.clip_create_allowed = true;
    snapshot.cameras[0].ptz = true;
    snapshot
}

fn authorize(runtime: &mut SmartHomeRuntime, principal: AgentId) {
    let _ = runtime.registry_mut().upsert_capability_grant(
        CapabilityGrant::for_all_smart_home(
            CapabilityGrantId::trusted("grant:blue-iris-test"),
            principal,
            PrivilegeTier::LowRisk,
            "test",
            1_000,
        )
        .with_expiry(20_000),
    );
}

fn authorize_commands(runtime: &mut SmartHomeRuntime, principal: AgentId) {
    let _ = runtime.registry_mut().upsert_capability_grant(
        CapabilityGrant::for_all_smart_home(
            CapabilityGrantId::trusted("grant:blue-iris-command-test"),
            principal,
            PrivilegeTier::HumanApproval,
            "test",
            1_000,
        )
        .with_expiry(20_000),
    );
}

fn start_json_server(
    responses: Vec<JsonValue>,
) -> (u16, Arc<Mutex<Vec<String>>>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let server_requests = Arc::clone(&requests);
    let handle = thread::spawn(move || {
        for response in responses {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut head = String::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                head.push_str(&line);
            }
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("Content-Length: "))
                .unwrap()
                .parse::<usize>()
                .unwrap();
            let mut body = vec![0u8; length];
            reader.read_exact(&mut body).unwrap();
            server_requests
                .lock()
                .unwrap()
                .push(String::from_utf8(body).unwrap());
            let body = serde_json::to_vec(&response).unwrap();
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let stream = reader.get_mut();
            stream.write_all(reply.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    (port, requests, handle)
}

#[derive(Debug)]
struct FixedTransport {
    snapshot: BlueIrisSnapshot,
    calls: Arc<AtomicUsize>,
}

impl BlueIrisTransport for FixedTransport {
    fn inspect(
        &mut self,
        _plan: &LocalHttpRequestPlan,
        _credentials: &BlueIrisCredentials,
    ) -> Result<BlueIrisSnapshot, BlueIrisError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.snapshot.clone())
    }

    fn set_manual_recording(
        &mut self,
        _plan: &LocalHttpRequestPlan,
        _credentials: &BlueIrisCredentials,
        camera: &str,
        enabled: bool,
    ) -> Result<BlueIrisCamera, BlueIrisError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let mut camera = self
            .snapshot
            .cameras
            .iter()
            .find(|candidate| candidate.short_name == camera)
            .cloned()
            .ok_or_else(|| BlueIrisError::VerificationFailed("camera missing".to_string()))?;
        camera.manual_recording = enabled;
        camera.recording = enabled;
        Ok(camera)
    }

    fn recall_ptz_preset(
        &mut self,
        _plan: &LocalHttpRequestPlan,
        _credentials: &BlueIrisCredentials,
        _camera: &str,
        _preset: u32,
    ) -> Result<(), BlueIrisError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn move_ptz_bounded(
        &mut self,
        _plan: &LocalHttpRequestPlan,
        _credentials: &BlueIrisCredentials,
        _camera: &str,
        _direction: BlueIrisPtzDirection,
        _speed: u32,
        _duration_ms: u64,
    ) -> Result<(), BlueIrisError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[test]
fn config_requires_https_outside_loopback() {
    assert!(BlueIrisConfig::new(
        BridgeId::trusted("blue-iris.bad"),
        "http://192.0.2.10:81",
        VaultRef::trusted("vault://blue-iris/bad")
    )
    .is_err());
    assert!(BlueIrisConfig::new(
        BridgeId::trusted("blue-iris.good"),
        "https://nvr.home:443",
        VaultRef::trusted("vault://blue-iris/good")
    )
    .is_ok());
}

#[test]
fn credentials_and_client_debug_are_redacted() {
    assert_eq!(
        format!("{:?}", credentials()),
        "BlueIrisCredentials([REDACTED])"
    );
    let client = BlueIrisClient::new(
        config(81),
        credentials(),
        FixedTransport {
            snapshot: snapshot(),
            calls: Arc::new(AtomicUsize::new(0)),
        },
    )
    .unwrap();
    let debug = format!("{client:?}");
    assert!(!debug.contains("operator"));
    assert!(!debug.contains("secret"));
}

#[test]
fn denied_read_reaches_no_transport() {
    let calls = Arc::new(AtomicUsize::new(0));
    let client = BlueIrisClient::new(
        config(81),
        credentials(),
        FixedTransport {
            snapshot: snapshot(),
            calls: Arc::clone(&calls),
        },
    )
    .unwrap();
    let mut integration = BlueIrisRuntimeIntegration::new(client);
    assert!(integration
        .inspect_and_install_authorized(
            &mut SmartHomeRuntime::new(),
            AgentId::trusted("agent:denied"),
            2_000
        )
        .is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn authorized_snapshot_installs_confirmed_camera_state() {
    let calls = Arc::new(AtomicUsize::new(0));
    let client = BlueIrisClient::new(
        config(81),
        credentials(),
        FixedTransport {
            snapshot: snapshot(),
            calls: Arc::clone(&calls),
        },
    )
    .unwrap();
    let mut integration = BlueIrisRuntimeIntegration::new(client);
    let mut runtime = SmartHomeRuntime::new();
    let principal = AgentId::trusted("agent:allowed");
    authorize(&mut runtime, principal.clone());
    let installed = integration
        .inspect_and_install_authorized(&mut runtime, principal, 2_000)
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(installed.cameras.len(), 1);
    let entity = runtime
        .registry()
        .entity(&installed.cameras[0].camera_entity_id)
        .unwrap();
    assert_eq!(entity.kind, EntityKind::Camera);
    assert_eq!(
        entity.state.as_ref().unwrap().confidence,
        StateConfidence::Confirmed
    );
    assert_eq!(
        entity.state.as_ref().unwrap().value,
        camera_value(&snapshot().cameras[0])
    );
}

#[test]
fn runtime_authorizes_validates_and_confirms_blue_iris_controls() {
    let calls = Arc::new(AtomicUsize::new(0));
    let client = BlueIrisClient::new(
        config(81),
        credentials(),
        FixedTransport {
            snapshot: commandable_snapshot(),
            calls: Arc::clone(&calls),
        },
    )
    .unwrap();
    let mut integration = BlueIrisRuntimeIntegration::new(client);
    let mut runtime = SmartHomeRuntime::new();
    let principal = AgentId::trusted("agent:controls");
    authorize(&mut runtime, principal.clone());
    authorize_commands(&mut runtime, principal.clone());
    let installed = integration
        .inspect_and_install_authorized(&mut runtime, principal.clone(), 2_000)
        .unwrap();
    let entity_id = installed.cameras[0].camera_entity_id.clone();
    let entity = runtime.registry().entity(&entity_id).unwrap();
    assert!(entity.capabilities.iter().any(
        |capability| capability.capability_id == CapabilityId::trusted("camera.recording")
    ));
    assert!(entity
        .capabilities
        .iter()
        .any(|capability| capability.capability_id == CapabilityId::trusted("camera.ptz")));

    let recording = RuntimeCommandToolRequest::new(
        entity_id.clone(),
        CommandType::DeviceControl(DeviceControlCommandType::SetCameraRecording),
        Value::Bool(true),
    );
    assert!(matches!(
        integration.dispatch_command_authorized(
            &mut runtime,
            AgentId::trusted("agent:denied-control"),
            recording.clone(),
            2_500,
        ),
        Err(BlueIrisError::Runtime(_))
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let invalid_move = RuntimeCommandToolRequest::new(
        entity_id.clone(),
        CommandType::DeviceControl(DeviceControlCommandType::MoveCameraPtz),
        Value::Object(vec![
            ("direction".to_string(), Value::Text("right".to_string())),
            ("speed".to_string(), Value::Integer(50)),
            ("duration_ms".to_string(), Value::Integer(5_001)),
        ]),
    );
    assert!(matches!(
        integration.dispatch_command_authorized(
            &mut runtime,
            principal.clone(),
            invalid_move,
            2_600,
        ),
        Err(BlueIrisError::InvalidCommandArguments { .. })
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let recording_result = integration
        .dispatch_command_authorized(&mut runtime, principal.clone(), recording, 3_000)
        .unwrap();
    let preset_result = integration
        .dispatch_command_authorized(
            &mut runtime,
            principal.clone(),
            RuntimeCommandToolRequest::new(
                entity_id.clone(),
                CommandType::DeviceControl(DeviceControlCommandType::RecallCameraPtzPreset),
                Value::Object(vec![("preset_id".to_string(), Value::Integer(4))]),
            ),
            4_000,
        )
        .unwrap();
    let move_result = integration
        .dispatch_command_authorized(
            &mut runtime,
            principal,
            RuntimeCommandToolRequest::new(
                entity_id.clone(),
                CommandType::DeviceControl(DeviceControlCommandType::MoveCameraPtz),
                Value::Object(vec![
                    ("direction".to_string(), Value::Text("right".to_string())),
                    ("speed".to_string(), Value::Integer(50)),
                    ("duration_ms".to_string(), Value::Integer(1)),
                ]),
            ),
            5_000,
        )
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    assert!(recording_result
        .message
        .as_deref()
        .is_some_and(|message| message.contains("manual recording started")));
    assert!(preset_result
        .message
        .as_deref()
        .is_some_and(|message| message.contains("preset 4")));
    assert!(move_result
        .message
        .as_deref()
        .is_some_and(|message| message.contains("bounded PTZ right")));
    let state = &runtime.registry().state(&entity_id).unwrap().value;
    assert!(matches!(
        state,
        Value::Object(fields)
            if fields.iter().any(|(field, value)|
                field == "manual_recording" && *value == Value::Bool(true))
    ));
}

#[test]
fn parser_skips_groups_and_sorts_cameras() {
    let value = json!({"result":"success","data":[
        {"optionDisplay":"All cameras","optionValue":"index","group":["back","front"]},
        {"optionDisplay":"Front Door","optionValue":"front","isEnabled":true,"isOnline":true},
        {"optionDisplay":"Back Yard","optionValue":"back","isEnabled":true,"isNoSignal":true}
    ]});
    let cameras = parse_camera_list(&value).unwrap();
    assert_eq!(
        cameras
            .iter()
            .map(|camera| camera.short_name.as_str())
            .collect::<Vec<_>>(),
        vec!["back", "front"]
    );
    assert!(cameras[1].online);
}

#[test]
fn challenge_hash_matches_documented_md5_shape() {
    let credentials = BlueIrisCredentials::new("user", "password").unwrap();
    assert_eq!(
        challenge_response(&credentials, "session").as_str(),
        "1ebbcff1aa924ce5f580a766e5ee8eef"
    );
}

#[test]
fn loopback_transport_performs_private_login_and_camlist_exchange() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let server_requests = Arc::clone(&requests);
    let responses = vec![
        json!({"result":"fail","session":"abc123"}),
        json!({"result":"success","session":"abc123","data":{"system name":"Home NVR","version":"6.0.9.8","admin":false,"ptz":true,"clipcreate":false,"tzone":420,"license":"must-not-persist"}}),
        json!({"result":"success","data":[{"optionDisplay":"Front Door","optionValue":"front","number":1,"isEnabled":true,"isOnline":true,"isNoSignal":false,"isRecording":true,"ptz":false,"audio":true}]}),
        json!({"result":"success"}),
    ];
    let handle = thread::spawn(move || {
        for response in responses {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut head = String::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                head.push_str(&line);
            }
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("Content-Length: "))
                .unwrap()
                .parse::<usize>()
                .unwrap();
            let mut body = vec![0u8; length];
            reader.read_exact(&mut body).unwrap();
            server_requests
                .lock()
                .unwrap()
                .push(String::from_utf8(body).unwrap());
            let body = serde_json::to_vec(&response).unwrap();
            let reply = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let stream = reader.get_mut();
            stream.write_all(reply.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    let mut client =
        BlueIrisClient::new(config(port), credentials(), BlueIrisLanTransport::default())
            .unwrap();
    let observed = client.inspect().unwrap();
    handle.join().unwrap();
    assert_eq!(observed.server.name, "Home NVR");
    assert_eq!(observed.cameras[0].short_name, "front");
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 4);
    assert_eq!(requests[0], r#"{"cmd":"login"}"#);
    assert!(requests[1].contains(r#""session":"abc123""#));
    assert!(requests[1].contains(r#""response":""#));
    assert!(!requests[1].contains("operator"));
    assert!(!requests[1].contains("secret"));
    assert!(requests[2].contains(r#""cmd":"camlist""#));
    assert!(requests[3].contains(r#""cmd":"logout""#));
    assert!(!format!("{observed:?}").contains("must-not-persist"));
}

#[test]
fn loopback_transport_proves_recording_readback_and_bounded_ptz_exchange() {
    let login = |session: &str, clip_create: bool| {
        vec![
            json!({"result":"fail","session":session}),
            json!({"result":"success","session":session,"data":{"system name":"Home NVR","version":"6.0.9.8","ptz":true,"clipcreate":clip_create}}),
        ]
    };
    let mut responses = login("recording", true);
    responses.extend([
        json!({"result":"success","data":{"manrec":true}}),
        json!({"result":"success","data":[{"optionDisplay":"Front Door","optionValue":"front","isEnabled":true,"isOnline":true,"isRecording":true,"isManRec":true,"ptz":true}]}),
        json!({"result":"success"}),
    ]);
    responses.extend(login("preset", false));
    responses.extend([json!({"result":"success"}), json!({"result":"success"})]);
    responses.extend(login("move", false));
    responses.extend([
        json!({"result":"success"}),
        json!({"result":"success"}),
        json!({"result":"success"}),
    ]);
    let (port, requests, handle) = start_json_server(responses);
    let mut client =
        BlueIrisClient::new(config(port), credentials(), BlueIrisLanTransport::default())
            .unwrap();
    let observed = client
        .set_manual_recording_and_verify("front", true)
        .unwrap();
    client.recall_ptz_preset("front", 4).unwrap();
    client
        .move_ptz_bounded("front", BlueIrisPtzDirection::Right, 50, 1)
        .unwrap();
    handle.join().unwrap();

    assert!(observed.manual_recording);
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 14);
    assert!(requests[2].contains(r#""cmd":"camconfig""#));
    assert!(requests[2].contains(r#""camera":"front""#));
    assert!(requests[2].contains(r#""manrec":true"#));
    assert!(requests[3].contains(r#""cmd":"camlist""#));
    assert!(requests[4].contains(r#""cmd":"logout""#));
    assert!(requests[7].contains(r#""button":104"#));
    assert!(requests[8].contains(r#""cmd":"logout""#));
    assert!(requests[11].contains(r#""joystick":640"#));
    assert!(requests[11].contains(r#""updown":1"#));
    assert!(requests[12].contains(r#""button":64"#));
    assert!(requests[12].contains(r#""updown":0"#));
    assert!(requests[13].contains(r#""cmd":"logout""#));
    assert!(requests.iter().all(|request| !request.contains("secret")));
}

#[test]
fn failed_ptz_start_attempts_stop_before_logout() {
    let responses = vec![
        json!({"result":"fail","session":"move-failure"}),
        json!({"result":"success","session":"move-failure","data":{"system name":"Home NVR","version":"6.0.9.8","ptz":true,"clipcreate":false}}),
        json!({"result":"fail","data":{"reason":"response lost after dispatch"}}),
        json!({"result":"success"}),
        json!({"result":"success"}),
    ];
    let (port, requests, handle) = start_json_server(responses);
    let mut client =
        BlueIrisClient::new(config(port), credentials(), BlueIrisLanTransport::default())
            .unwrap();
    assert!(matches!(
        client.move_ptz_bounded("front", BlueIrisPtzDirection::Left, 25, 1),
        Err(BlueIrisError::Api { command: "ptz", .. })
    ));
    handle.join().unwrap();

    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 5);
    assert!(requests[2].contains(r#""updown":1"#));
    assert!(requests[3].contains(r#""button":64"#));
    assert!(requests[3].contains(r#""updown":0"#));
    assert!(requests[4].contains(r#""cmd":"logout""#));
}

#[test]
fn response_bounds_are_enforced() {
    let response = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
    assert!(matches!(
        decode_http_response(response, 1),
        Err(BlueIrisError::ResponseTooLarge { limit: 1 })
    ));
}
