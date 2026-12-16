use super::*;
use smart_home_core::{CapabilityGrant, CapabilityGrantId, PrivilegeTier};
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

fn credentials() -> FrigateCredentials {
    FrigateCredentials::new("operator", "secret-password").unwrap()
}

fn config(port: u16) -> FrigateConfig {
    FrigateConfig::new(
        BridgeId::trusted("frigate.test"),
        format!("http://127.0.0.1:{port}"),
        VaultRef::trusted("vault://frigate/test"),
    )
    .unwrap()
}

fn snapshot() -> FrigateSnapshot {
    FrigateSnapshot {
        version: "0.15.1".to_string(),
        cameras: vec![
            FrigateCameraStats {
                name: "back".to_string(),
                camera_fps: 5.0,
                process_fps: 5.0,
                skipped_fps: 0.0,
                detection_fps: 1.2,
                detection_enabled: true,
                connection_quality: Some("poor".to_string()),
                expected_fps: Some(5.0),
                reconnects_last_hour: Some(2),
                stalls_last_hour: Some(1),
            },
            FrigateCameraStats {
                name: "front".to_string(),
                camera_fps: 5.0,
                process_fps: 5.0,
                skipped_fps: 0.0,
                detection_fps: 2.5,
                detection_enabled: true,
                connection_quality: Some("excellent".to_string()),
                expected_fps: Some(5.0),
                reconnects_last_hour: Some(0),
                stalls_last_hour: Some(0),
            },
        ],
    }
}

#[derive(Debug)]
struct FixedTransport {
    snapshot: FrigateSnapshot,
    calls: Arc<AtomicUsize>,
}

impl FrigateTransport for FixedTransport {
    fn inspect(
        &mut self,
        _plans: &FrigateRequestPlans,
        _credentials: &FrigateCredentials,
    ) -> Result<FrigateSnapshot, FrigateError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.snapshot.clone())
    }
}

fn authorize(runtime: &mut SmartHomeRuntime, principal: AgentId) {
    let _ = runtime.registry_mut().upsert_capability_grant(
        CapabilityGrant::for_all_smart_home(
            CapabilityGrantId::trusted("grant:frigate-test"),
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
    assert!(FrigateConfig::new(
        BridgeId::trusted("frigate.bad"),
        "http://192.0.2.10:8971",
        VaultRef::trusted("vault://frigate/bad")
    )
    .is_err());
    assert!(FrigateConfig::new(
        BridgeId::trusted("frigate.good"),
        "https://frigate.home:8971",
        VaultRef::trusted("vault://frigate/good")
    )
    .is_ok());
    assert!(FrigateConfig::new(
        BridgeId::trusted("frigate.embedded"),
        "https://operator:secret@frigate.home:8971",
        VaultRef::trusted("vault://frigate/embedded")
    )
    .is_err());
}

#[test]
fn credentials_and_client_debug_are_redacted() {
    assert_eq!(
        format!("{:?}", credentials()),
        "FrigateCredentials([REDACTED])"
    );
    let client = FrigateClient::new(
        config(8971),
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
    assert!(!debug.contains("Cookie"));
}

#[test]
fn denied_read_reaches_no_transport() {
    let calls = Arc::new(AtomicUsize::new(0));
    let client = FrigateClient::new(
        config(8971),
        credentials(),
        FixedTransport {
            snapshot: snapshot(),
            calls: Arc::clone(&calls),
        },
    )
    .unwrap();
    let mut integration = FrigateRuntimeIntegration::new(client);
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
    let client = FrigateClient::new(
        config(8971),
        credentials(),
        FixedTransport {
            snapshot: snapshot(),
            calls: Arc::clone(&calls),
        },
    )
    .unwrap();
    let mut integration = FrigateRuntimeIntegration::new(client);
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
        Health::Degraded
    );
    assert_eq!(
        runtime
            .registry()
            .device(&installed.cameras[1].device_id)
            .unwrap()
            .health,
        Health::Online
    );
}

#[test]
fn stats_parser_sorts_cameras_and_rejects_unknown_quality() {
    let body = br#"{"cameras":{"front":{"camera_fps":5.0,"process_fps":5.0,"skipped_fps":0.0,"detection_fps":2.0,"detection_enabled":true,"connection_quality":"excellent"},"back":{"camera_fps":0.0,"process_fps":0.0,"skipped_fps":0.0,"detection_fps":0.0,"detection_enabled":false,"connection_quality":"unusable"}}}"#;
    let cameras = parse_stats(body).unwrap();
    assert_eq!(
        cameras
            .iter()
            .map(|camera| camera.name.as_str())
            .collect::<Vec<_>>(),
        vec!["back", "front"]
    );
    assert_eq!(camera_health(&cameras[0]), Health::Offline);
    let invalid = br#"{"cameras":{"front":{"camera_fps":5.0,"process_fps":5.0,"skipped_fps":0.0,"detection_fps":2.0,"detection_enabled":true,"connection_quality":"mystery"}}}"#;
    assert!(parse_stats(invalid).is_err());
}

#[test]
fn loopback_transport_keeps_login_and_cookie_material_private() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let server_requests = Arc::clone(&requests);
    let responses = vec![
        (
            "200 OK",
            vec![(
                "Set-Cookie",
                "frigate-token=secret.jwt.value; Path=/; HttpOnly; Secure; SameSite=strict",
            )],
            r#"{"message":"Login successful"}"#.to_string(),
        ),
        ("200 OK", vec![], r#""0.15.1""#.to_string()),
        (
            "200 OK",
            vec![],
            r#"{"cameras":{"front":{"camera_fps":5.0,"process_fps":5.0,"skipped_fps":0.0,"detection_fps":2.5,"detection_enabled":true,"connection_quality":"excellent","expected_fps":5.0,"reconnects_last_hour":0,"stalls_last_hour":0},"back":{"camera_fps":4.8,"process_fps":4.7,"skipped_fps":0.1,"detection_fps":1.0,"detection_enabled":true,"connection_quality":"fair","expected_fps":5.0,"reconnects_last_hour":0,"stalls_last_hour":0}}}"#.to_string(),
        ),
        (
            "303 See Other",
            vec![(
                "Set-Cookie",
                "frigate-token=; Path=/; Max-Age=0; HttpOnly; Secure",
            )],
            String::new(),
        ),
    ];
    let handle = thread::spawn(move || {
        for (status, headers, body) in responses {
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
            let mut reply = format!("HTTP/1.1 {status}\r\n");
            for (name, value) in headers {
                reply.push_str(&format!("{name}: {value}\r\n"));
            }
            reply.push_str(&format!(
                "Content-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            ));
            let stream = reader.get_mut();
            stream.write_all(reply.as_bytes()).unwrap();
            stream.write_all(body.as_bytes()).unwrap();
        }
    });

    let mut client =
        FrigateClient::new(config(port), credentials(), FrigateLanTransport::default())
            .unwrap();
    let observed = client.inspect().unwrap();
    handle.join().unwrap();
    assert_eq!(observed.version, "0.15.1");
    assert_eq!(observed.cameras[0].name, "back");
    assert!(!format!("{observed:?}").contains("secret.jwt.value"));

    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 4);
    assert!(requests[0].0.starts_with("POST /api/login HTTP/1.1"));
    assert_eq!(
        requests[0].1,
        r#"{"password":"secret-password","user":"operator"}"#
    );
    assert!(requests[1].0.starts_with("GET /api/version HTTP/1.1"));
    assert!(requests[2].0.starts_with("GET /api/stats HTTP/1.1"));
    assert!(requests[3].0.starts_with("GET /api/logout HTTP/1.1"));
    assert!(requests[1..].iter().all(|(head, body)| head
        .contains("Cookie: frigate-token=secret.jwt.value")
        && body.is_empty()));
    assert!(requests[1..]
        .iter()
        .all(|(head, _)| !head.contains("secret-password") && !head.contains("operator")));
}

#[test]
fn failed_snapshot_validation_still_logs_out() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let server_requests = Arc::clone(&requests);
    let responses = vec![
        (
            "200 OK",
            vec![("Set-Cookie", "frigate-token=secret.jwt; Path=/; HttpOnly")],
            "application/json",
            br#"{"message":"Login successful"}"#.to_vec(),
        ),
        ("200 OK", vec![], "text/plain", b"not an image".to_vec()),
        ("303 See Other", vec![], "application/json", Vec::new()),
    ];
    let handle = thread::spawn(move || {
        for (status, headers, content_type, body) in responses {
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
            let mut reply = format!("HTTP/1.1 {status}\r\n");
            for (name, value) in headers {
                reply.push_str(&format!("{name}: {value}\r\n"));
            }
            reply.push_str(&format!(
                "Content-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            ));
            let stream = reader.get_mut();
            stream.write_all(reply.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        }
    });

    let mut transport = FrigateLanTransport::default();
    let error = transport
        .fetch_snapshot_pinned(
            &config(address.port()),
            &credentials(),
            "Front Door",
            "127.0.0.1",
            address,
            1_024,
        )
        .unwrap_err();
    handle.join().unwrap();
    assert!(matches!(error, FrigateError::Validation(_)));
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(requests[1].starts_with("GET /api/Front%20Door/latest.jpg HTTP/1.1"));
    assert!(requests[2].starts_with("GET /api/logout HTTP/1.1"));
    assert!(requests[1..]
        .iter()
        .all(|head| head.contains("Cookie: frigate-token=secret.jwt")));
}

#[test]
fn cookie_and_response_bounds_are_enforced() {
    assert!(extract_session_cookie(&[Header {
        name: "Set-Cookie".to_string(),
        value: "frigate-token=bad value; Path=/".to_string(),
    }])
    .is_err());
    let response = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
    assert!(matches!(
        decode_http_response(response, 1),
        Err(FrigateError::ResponseTooLarge { limit: 1 })
    ));
}
