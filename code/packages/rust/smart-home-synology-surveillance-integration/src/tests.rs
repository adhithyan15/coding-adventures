use super::*;
use smart_home_core::{CapabilityGrant, CapabilityGrantId, PrivilegeTier};
use std::io::{BufRead, BufReader, Cursor};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use tls_platform::{TlsConnectionSummary, TlsError, TlsStream, TlsVersion, VerifyMode};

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
        panic!("pinned Synology transport must not resolve the endpoint hostname")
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
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.response.read(buffer)
    }
}

impl Write for RecordingTlsStream {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.capture
            .lock()
            .unwrap()
            .request
            .extend_from_slice(buffer);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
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
        panic!("summary is not used by the Synology transport")
    }
}

fn credentials() -> SynologyCredentials {
    SynologyCredentials::new("operator", "secret-password").unwrap()
}

fn config(port: u16) -> SynologyConfig {
    SynologyConfig::new(
        BridgeId::trusted("synology.test"),
        format!("http://127.0.0.1:{port}"),
        VaultRef::trusted("vault://synology/test"),
    )
    .unwrap()
}

#[test]
fn reviewed_socket_pinning_keeps_canonical_tls_identity_and_strict_verification() {
    let response = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 26\r\nConnection: close\r\n\r\n{\"success\":true,\"data\":{}}".to_vec();
    let capture = Arc::new(Mutex::new(TlsCapture::default()));
    let address: SocketAddr = "192.0.2.44:443".parse().unwrap();
    let connector = RecordingConnector {
        response,
        capture: Arc::clone(&capture),
    };
    let config = SynologyConfig::new(
        BridgeId::trusted("synology.test"),
        "https://diskstation.example",
        VaultRef::trusted("vault://synology/test"),
    )
    .unwrap();
    let plans = SynologyRequestPlans::new(&config).unwrap();
    let mut transport =
        SynologyLanTransport::new(Box::new(connector), TlsConfig::https_default())
            .with_pinned_address(address);

    transport.request(&plans.api_info, None, &[]).unwrap();
    let capture = capture.lock().unwrap();
    assert_eq!(
        capture.connects,
        vec![("diskstation.example".to_string(), address, true)]
    );
    let request = String::from_utf8_lossy(&capture.request);
    assert!(request.starts_with("GET /webapi/query.cgi?"));
    assert!(request.contains("Host: diskstation.example"));
}

fn snapshot() -> SynologySnapshot {
    SynologySnapshot {
        info: SynologySurveillanceInfo {
            version: "9.2-11289".to_string(),
            camera_count: 2,
            maximum_camera_count: Some(40),
            user_privilege: Some(4),
            allow_snapshot: Some(true),
            allow_manual_recording: Some(false),
        },
        cameras: vec![
            SynologyCamera {
                id: 10,
                name: "Back".to_string(),
                vendor: "Axis".to_string(),
                model: "P3265-LV".to_string(),
                channel: Some("1".to_string()),
                status: 3,
            },
            SynologyCamera {
                id: 20,
                name: "Front".to_string(),
                vendor: "Synology".to_string(),
                model: "BC500".to_string(),
                channel: Some("1".to_string()),
                status: 1,
            },
        ],
    }
}

#[derive(Debug)]
struct FixedTransport {
    snapshot: SynologySnapshot,
    calls: Arc<AtomicUsize>,
}

impl SynologyTransport for FixedTransport {
    fn inspect(
        &mut self,
        _plans: &SynologyRequestPlans,
        _credentials: &SynologyCredentials,
    ) -> Result<SynologySnapshot, SynologyError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.snapshot.clone())
    }
}

fn authorize(runtime: &mut SmartHomeRuntime, principal: AgentId) {
    let _ = runtime.registry_mut().upsert_capability_grant(
        CapabilityGrant::for_all_smart_home(
            CapabilityGrantId::trusted("grant:synology-test"),
            principal,
            PrivilegeTier::LowRisk,
            "test",
            1_000,
        )
        .with_expiry(20_000),
    );
}

#[test]
fn config_requires_https_outside_loopback() {
    assert!(SynologyConfig::new(
        BridgeId::trusted("synology.bad"),
        "http://192.0.2.10:5000",
        VaultRef::trusted("vault://synology/bad")
    )
    .is_err());
    assert!(SynologyConfig::new(
        BridgeId::trusted("synology.good"),
        "https://diskstation.home:5001",
        VaultRef::trusted("vault://synology/good")
    )
    .is_ok());
    assert!(SynologyConfig::new(
        BridgeId::trusted("synology.embedded"),
        "https://operator:secret@diskstation.home:5001",
        VaultRef::trusted("vault://synology/embedded")
    )
    .is_err());
}

#[test]
fn credentials_and_client_debug_are_redacted() {
    assert_eq!(
        format!("{:?}", credentials()),
        "SynologyCredentials([REDACTED])"
    );
    let client = SynologyClient::new(
        config(5001),
        credentials(),
        FixedTransport {
            snapshot: snapshot(),
            calls: Arc::new(AtomicUsize::new(0)),
        },
    )
    .unwrap();
    let debug = format!("{client:?}");
    assert!(!debug.contains("operator"));
    assert!(!debug.contains("secret-password"));
    assert!(!debug.contains("_sid"));
}

#[test]
fn denied_read_reaches_no_transport() {
    let calls = Arc::new(AtomicUsize::new(0));
    let client = SynologyClient::new(
        config(5001),
        credentials(),
        FixedTransport {
            snapshot: snapshot(),
            calls: Arc::clone(&calls),
        },
    )
    .unwrap();
    let mut integration = SynologyRuntimeIntegration::new(client);
    assert!(integration
        .inspect_and_install_authorized(
            &mut SmartHomeRuntime::new(),
            AgentId::trusted("agent:denied"),
            2_000,
        )
        .is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn authorized_snapshot_installs_confirmed_health_state() {
    let calls = Arc::new(AtomicUsize::new(0));
    let client = SynologyClient::new(
        config(5001),
        credentials(),
        FixedTransport {
            snapshot: snapshot(),
            calls: Arc::clone(&calls),
        },
    )
    .unwrap();
    let mut integration = SynologyRuntimeIntegration::new(client);
    let mut runtime = SmartHomeRuntime::new();
    let principal = AgentId::trusted("agent:allowed");
    authorize(&mut runtime, principal.clone());
    let installed = integration
        .inspect_and_install_authorized(&mut runtime, principal, 2_000)
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(installed.cameras.len(), 2);
    let back = runtime
        .registry()
        .entity(&installed.cameras[0].camera_entity_id)
        .unwrap();
    assert_eq!(back.kind, EntityKind::Camera);
    assert_eq!(
        back.state.as_ref().unwrap().confidence,
        StateConfidence::Confirmed
    );
    assert_eq!(
        runtime
            .registry()
            .device(&installed.cameras[0].device_id)
            .unwrap()
            .health,
        Health::Offline
    );
    assert_eq!(
        runtime
            .registry()
            .device(&installed.cameras[1].device_id)
            .unwrap()
            .health,
        Health::Online
    );
    assert!(back
        .capabilities
        .iter()
        .any(|capability| capability.capability_id.as_str() == "camera.snapshot"));
}

#[test]
fn snapshot_capability_requires_explicit_nvr_permission() {
    let mut snapshot = snapshot();
    snapshot.info.allow_snapshot = Some(false);
    let config = config(5001);
    let mut runtime = SmartHomeRuntime::new();
    let installed = install_snapshot(&mut runtime, &config, &snapshot, 2_000).unwrap();
    let entity = runtime
        .registry()
        .entity(&installed.cameras[0].camera_entity_id)
        .unwrap();
    assert!(!entity
        .capabilities
        .iter()
        .any(|capability| capability.capability_id.as_str() == "camera.snapshot"));
}

#[test]
fn api_catalog_fails_closed_on_old_or_unsafe_advertisements() {
    let old = br#"{"success":true,"data":{"SYNO.API.Auth":{"path":"auth.cgi","minVersion":1,"maxVersion":6},"SYNO.SurveillanceStation.Info":{"path":"entry.cgi","minVersion":1,"maxVersion":5},"SYNO.SurveillanceStation.Camera":{"path":"entry.cgi","minVersion":1,"maxVersion":8}}}"#;
    assert!(matches!(
        parse_api_catalog(old),
        Err(SynologyError::UnsupportedApi {
            api: CAMERA_API,
            ..
        })
    ));
    let unsafe_path = br#"{"success":true,"data":{"SYNO.API.Auth":{"path":"https://evil.test/auth.cgi","minVersion":1,"maxVersion":6},"SYNO.SurveillanceStation.Info":{"path":"entry.cgi","minVersion":1,"maxVersion":5},"SYNO.SurveillanceStation.Camera":{"path":"entry.cgi","minVersion":1,"maxVersion":9}}}"#;
    assert!(parse_api_catalog(unsafe_path).is_err());
}

#[test]
fn camera_parser_sorts_ids_and_rejects_unknown_status() {
    let data = serde_json::json!({
        "total": 3,
        "cameras": [
            {"id": 20, "name": "Front", "vendor": "Synology", "model": "BC500", "channel": "1", "status": 1},
            {"id": 10, "newName": "Back", "vendor": "Axis", "model": "P3265-LV", "channel": "1", "status": 9}
        ]
    });
    let cameras = parse_cameras(data).unwrap();
    assert_eq!(
        cameras.iter().map(|camera| camera.id).collect::<Vec<_>>(),
        vec![10, 20]
    );
    assert_eq!(camera_health(&cameras[0]), Health::Degraded);
    let invalid = serde_json::json!({
        "total": 1,
        "cameras": [{"id": 1, "name": "Bad", "vendor": "Test", "model": "Test", "status": 99}]
    });
    assert!(parse_cameras(invalid).is_err());
}

#[test]
fn loopback_transport_discovers_apis_and_keeps_session_material_private() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let server_requests = Arc::clone(&requests);
    let responses = vec![
        r#"{"success":true,"data":{"SYNO.API.Auth":{"path":"auth.cgi","minVersion":1,"maxVersion":6},"SYNO.SurveillanceStation.Info":{"path":"entry.cgi","minVersion":1,"maxVersion":5},"SYNO.SurveillanceStation.Camera":{"path":"entry.cgi","minVersion":1,"maxVersion":9}}}"#,
        r#"{"success":true,"data":{"sid":"secret.sid.value","synotoken":"secret-token"}}"#,
        r#"{"success":true,"data":{"version":{"major":9,"minor":2,"build":11289},"cameraNumber":2,"maxCameraSupport":40,"userPriv":4,"allowSnapshot":true,"allowManualRec":false}}"#,
        r#"{"success":true,"data":{"total":2,"cameras":[{"id":20,"name":"Front","vendor":"Synology","model":"BC500","channel":"1","status":1},{"id":10,"newName":"Back","vendor":"Axis","model":"P3265-LV","channel":"1","status":3}]}}"#,
        r#"{"success":true}"#,
    ];
    let handle = thread::spawn(move || {
        for body in responses {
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
                .unwrap_or("0")
                .parse::<usize>()
                .unwrap();
            let mut request_body = vec![0u8; length];
            reader.read_exact(&mut request_body).unwrap();
            server_requests
                .lock()
                .unwrap()
                .push((head, String::from_utf8(request_body).unwrap()));
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            reader.get_mut().write_all(reply.as_bytes()).unwrap();
        }
    });

    let mut client =
        SynologyClient::new(config(port), credentials(), SynologyLanTransport::default())
            .unwrap();
    let observed = client.inspect().unwrap();
    handle.join().unwrap();
    assert_eq!(observed.info.version, "9.2-11289");
    assert_eq!(observed.cameras[0].id, 10);
    assert!(!format!("{observed:?}").contains("secret.sid.value"));

    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 5);
    assert!(requests[0].0.starts_with("GET /webapi/query.cgi?"));
    assert!(requests[1].0.starts_with("POST /webapi/auth.cgi HTTP/1.1"));
    assert_eq!(
        requests[1].1,
        "api=SYNO.API.Auth&method=login&version=6&account=operator&passwd=secret-password&session=SurveillanceStation&format=sid&enable_syno_token=yes"
    );
    assert!(requests[2].0.starts_with("GET /webapi/entry.cgi?"));
    assert!(requests[2].0.contains("method=GetInfo"));
    assert!(requests[3].0.contains("method=List"));
    assert!(requests[3].0.contains("blPrivilege=true"));
    assert!(requests[4].0.contains("method=logout"));
    assert!(requests[2..]
        .iter()
        .all(|(head, body)| head.contains("_sid=secret.sid.value")
            && head.contains("SynoToken=secret-token")
            && body.is_empty()));
    assert!(requests[2..]
        .iter()
        .all(|(head, _)| { !head.contains("secret-password") && !head.contains("operator") }));
}

#[test]
fn rejected_snapshot_setup_logs_out_the_open_session() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let server_requests = Arc::clone(&requests);
    let responses = vec![
        r#"{"success":true,"data":{"SYNO.API.Auth":{"path":"auth.cgi","minVersion":1,"maxVersion":6},"SYNO.SurveillanceStation.Info":{"path":"entry.cgi","minVersion":1,"maxVersion":5},"SYNO.SurveillanceStation.Camera":{"path":"entry.cgi","minVersion":1,"maxVersion":9}}}"#,
        r#"{"success":true,"data":{"sid":"secret.sid.value","synotoken":"secret-token"}}"#,
        r#"{"success":true,"data":{"version":{"major":9,"minor":2,"build":11289},"cameraNumber":1,"maxCameraSupport":40,"userPriv":4,"allowSnapshot":false,"allowManualRec":false}}"#,
        r#"{"success":true}"#,
    ];
    let handle = thread::spawn(move || {
        for body in responses {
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
                .unwrap_or("0")
                .parse::<usize>()
                .unwrap();
            let mut request_body = vec![0u8; length];
            reader.read_exact(&mut request_body).unwrap();
            server_requests.lock().unwrap().push(head);
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            reader.get_mut().write_all(reply.as_bytes()).unwrap();
        }
    });

    let config = config(port);
    let mut transport = SynologyLanTransport::default();
    let error = transport
        .open_snapshot_session(&config, &credentials(), 20)
        .unwrap_err();
    handle.join().unwrap();
    assert!(matches!(error, SynologyError::SnapshotNotAllowed));
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 4);
    assert!(requests[3].contains("method=logout"));
    assert!(requests[3].contains("_sid=secret.sid.value"));
    assert!(requests[3].contains("SynoToken=secret-token"));
}

#[test]
fn response_bounds_and_api_errors_are_enforced() {
    let response = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
    assert!(matches!(
        decode_http_response(response, 1),
        Err(SynologyError::ResponseTooLarge { limit: 1 })
    ));
    let error = br#"{"success":false,"error":{"code":105}}"#;
    assert!(matches!(
        parse_api_data(error, "camera list"),
        Err(SynologyError::Api {
            operation: "camera list",
            code: 105
        })
    ));
}
