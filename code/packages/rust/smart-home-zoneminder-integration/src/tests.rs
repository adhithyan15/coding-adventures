use super::*;
use smart_home_core::{CapabilityGrant, CapabilityGrantId, PrivilegeTier};
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

fn credentials() -> ZoneMinderCredentials {
    ZoneMinderCredentials::new("operator name", "secret&password").unwrap()
}

fn config(port: u16) -> ZoneMinderConfig {
    ZoneMinderConfig::new(
        BridgeId::trusted("zoneminder.test"),
        format!("http://127.0.0.1:{port}/zm"),
        VaultRef::trusted("vault://zoneminder/test"),
    )
    .unwrap()
}

fn snapshot() -> ZoneMinderSnapshot {
    ZoneMinderSnapshot {
        version: "1.36.33".to_string(),
        api_version: "2.0".to_string(),
        monitors: vec![
            ZoneMinderMonitor {
                id: 1,
                name: "Back".to_string(),
                enabled: true,
                capturing: "Always".to_string(),
                analysing: "Always".to_string(),
                recording: "OnMotion".to_string(),
                status: "NoSignal".to_string(),
                capture_fps: Some(0.0),
                analysis_fps: Some(0.0),
                capture_bandwidth: Some(0),
            },
            ZoneMinderMonitor {
                id: 2,
                name: "Front".to_string(),
                enabled: true,
                capturing: "Always".to_string(),
                analysing: "Always".to_string(),
                recording: "OnMotion".to_string(),
                status: "Connected".to_string(),
                capture_fps: Some(5.0),
                analysis_fps: Some(1.67),
                capture_bandwidth: Some(52_095),
            },
        ],
    }
}

#[derive(Debug)]
struct FixedTransport {
    snapshot: ZoneMinderSnapshot,
    calls: Arc<AtomicUsize>,
}

impl ZoneMinderTransport for FixedTransport {
    fn inspect(
        &mut self,
        _plans: &ZoneMinderRequestPlans,
        _credentials: &ZoneMinderCredentials,
    ) -> Result<ZoneMinderSnapshot, ZoneMinderError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.snapshot.clone())
    }
}

fn authorize(runtime: &mut SmartHomeRuntime, principal: AgentId) {
    let _ = runtime.registry_mut().upsert_capability_grant(
        CapabilityGrant::for_all_smart_home(
            CapabilityGrantId::trusted("grant:zoneminder-test"),
            principal,
            PrivilegeTier::LowRisk,
            "test",
            1_000,
        )
        .with_expiry(20_000),
    );
}

#[test]
fn config_requires_https_outside_loopback_and_allows_path_prefix() {
    assert!(ZoneMinderConfig::new(
        BridgeId::trusted("zoneminder.bad"),
        "http://192.0.2.10/zm",
        VaultRef::trusted("vault://zoneminder/bad")
    )
    .is_err());
    let config = ZoneMinderConfig::new(
        BridgeId::trusted("zoneminder.good"),
        "https://zoneminder.home/zm",
        VaultRef::trusted("vault://zoneminder/good"),
    )
    .unwrap();
    assert_eq!(
        config.api_path(MONITORS_PATH).unwrap(),
        "/zm/api/monitors.json"
    );
    assert!(ZoneMinderConfig::new(
        BridgeId::trusted("zoneminder.embedded"),
        "https://operator:secret@zoneminder.home/zm",
        VaultRef::trusted("vault://zoneminder/embedded")
    )
    .is_err());
}

#[test]
fn credentials_and_client_debug_are_redacted() {
    assert_eq!(
        format!("{:?}", credentials()),
        "ZoneMinderCredentials([REDACTED])"
    );
    let client = ZoneMinderClient::new(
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
    assert!(!debug.contains("secret"));
    assert!(!debug.contains("token="));
}

#[test]
fn denied_read_reaches_no_transport() {
    let calls = Arc::new(AtomicUsize::new(0));
    let client = ZoneMinderClient::new(
        config(8971),
        credentials(),
        FixedTransport {
            snapshot: snapshot(),
            calls: Arc::clone(&calls),
        },
    )
    .unwrap();
    let mut integration = ZoneMinderRuntimeIntegration::new(client);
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
fn authorized_snapshot_installs_confirmed_monitor_health() {
    let calls = Arc::new(AtomicUsize::new(0));
    let client = ZoneMinderClient::new(
        config(8971),
        credentials(),
        FixedTransport {
            snapshot: snapshot(),
            calls: Arc::clone(&calls),
        },
    )
    .unwrap();
    let mut integration = ZoneMinderRuntimeIntegration::new(client);
    let mut runtime = SmartHomeRuntime::new();
    let principal = AgentId::trusted("agent:allowed");
    authorize(&mut runtime, principal.clone());
    let installed = integration
        .inspect_and_install_authorized(&mut runtime, principal, 2_000)
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(installed.cameras.len(), 2);
    assert_eq!(
        runtime
            .registry()
            .device(&installed.cameras[0].device_id)
            .unwrap()
            .health,
        Health::Offline
    );
    let front = runtime
        .registry()
        .entity(&installed.cameras[1].camera_entity_id)
        .unwrap();
    assert_eq!(front.kind, EntityKind::Camera);
    assert_eq!(
        front.state.as_ref().unwrap().confidence,
        StateConfidence::Confirmed
    );
}

#[test]
fn parser_orders_monitors_and_rejects_duplicate_ids_or_unknown_status() {
    let body = br#"{"monitors":[{"Monitor":{"Id":"2","Name":"Front","Enabled":"1","Capturing":"Always","Analysing":"Always","Recording":"OnMotion"},"Monitor_Status":{"MonitorId":"2","Status":"Connected","CaptureFPS":"5.00","AnalysisFPS":"1.67","CaptureBandwidth":"52095"}},{"Monitor":{"Id":"1","Name":"Back","Enabled":"0","Capturing":"None","Analysing":"None","Recording":"None"},"Monitor_Status":{"MonitorId":"1","Status":"NotRunning","CaptureFPS":"0","AnalysisFPS":"0","CaptureBandwidth":"0"}}]}"#;
    let monitors = parse_monitors(body).unwrap();
    assert_eq!(
        monitors
            .iter()
            .map(|monitor| monitor.id)
            .collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert_eq!(monitor_health(&monitors[0]), Health::Offline);
    assert_eq!(monitor_health(&monitors[1]), Health::Online);

    let duplicate = br#"{"monitors":[{"Monitor":{"Id":"1","Name":"A","Enabled":"1","Capturing":"Always","Analysing":"Always","Recording":"Always"},"Monitor_Status":{"Status":"Signal"}},{"Monitor":{"Id":"1","Name":"B","Enabled":"1","Capturing":"Always","Analysing":"Always","Recording":"Always"},"Monitor_Status":{"Status":"Signal"}}]}"#;
    assert!(parse_monitors(duplicate).is_err());
    let unknown = br#"{"monitors":[{"Monitor":{"Id":"1","Name":"A","Enabled":"1","Capturing":"Always","Analysing":"Always","Recording":"Always"},"Monitor_Status":{"Status":"Maybe"}}]}"#;
    assert!(parse_monitors(unknown).is_err());
}

#[test]
fn loopback_transport_uses_exact_api_v2_token_flow() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let server_requests = Arc::clone(&requests);
    let responses = vec![
        r#"{"access_token":"secret.jwt.value","access_token_expires":3600,"refresh_token":"refresh.secret","refresh_token_expires":86400,"version":"1.36.33","apiversion":"2.0"}"#,
        r#"{"version":"1.36.33","apiversion":"2.0"}"#,
        r#"{"monitors":[{"Monitor":{"Id":"2","Name":"Front","Enabled":"1","Capturing":"Always","Analysing":"Always","Recording":"OnMotion"},"Monitor_Status":{"MonitorId":"2","Status":"Connected","CaptureFPS":"5.00","AnalysisFPS":"1.67","CaptureBandwidth":"52095"}}]}"#,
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
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            reader.get_mut().write_all(reply.as_bytes()).unwrap();
        }
    });

    let mut client = ZoneMinderClient::new(
        config(port),
        credentials(),
        ZoneMinderLanTransport::default(),
    )
    .unwrap();
    let observed = client.inspect().unwrap();
    handle.join().unwrap();
    assert_eq!(observed.version, "1.36.33");
    assert_eq!(observed.monitors[0].name, "Front");
    assert!(!format!("{observed:?}").contains("secret.jwt.value"));

    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(requests[0]
        .0
        .starts_with("POST /zm/api/host/login.json HTTP/1.1"));
    assert!(requests[0]
        .0
        .contains("Content-Type: application/x-www-form-urlencoded"));
    assert_eq!(requests[0].1, "user=operator%20name&pass=secret%26password");
    assert!(requests[1]
        .0
        .starts_with("GET /zm/api/host/getVersion.json?token=secret.jwt.value HTTP/1.1"));
    assert!(requests[2]
        .0
        .starts_with("GET /zm/api/monitors.json?token=secret.jwt.value HTTP/1.1"));
    assert!(requests[1..].iter().all(|(_, body)| body.is_empty()));
    assert!(requests[1..].iter().all(|(head, _)| {
        !head.contains("secret%26password") && !head.contains("operator%20name")
    }));
}

#[test]
fn token_and_response_bounds_are_enforced() {
    let bad_login =
        br#"{"access_token":"bad token","access_token_expires":3600,"apiversion":"2.0"}"#;
    assert!(parse_access_token(bad_login).is_err());
    let injected =
        br#"{"access_token":"bad.jwt&token.value","access_token_expires":3600,"apiversion":"2.0"}"#;
    assert!(parse_access_token(injected).is_err());
    let response = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
    assert!(matches!(
        decode_http_response(response, 1),
        Err(ZoneMinderError::ResponseTooLarge { limit: 1 })
    ));
}
