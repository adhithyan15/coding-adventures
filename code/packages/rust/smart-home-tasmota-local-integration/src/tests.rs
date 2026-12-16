use super::*;
use smart_home_core::{CapabilityGrant, CapabilityGrantId, PrivilegeTier};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

const SNAPSHOT: &str = r#"{"Status":{"Module":18,"DeviceName":"Workshop Lamp","FriendlyName":["Bench Lamp"],"Topic":"tasmota_workshop"},"StatusFWR":{"Version":"14.6.0"},"StatusNET":{"Hostname":"tasmota-workshop","IPAddress":"192.0.2.40","Mac":"AA:BB:CC:DD:EE:FF"},"StatusSTS":{"POWER":"ON","Dimmer":40,"HSBColor":"30,50,40","CT":250},"StatusSNS":{"Time":"2026-08-02T12:00:00","ENERGY":{"Power":12.5,"Voltage":121,"Current":0.1}}}"#;
const VERIFIED: &str = r#"{"Status":{"Module":18,"DeviceName":"Workshop Lamp","FriendlyName":["Bench Lamp"],"Topic":"tasmota_workshop"},"StatusFWR":{"Version":"14.6.0"},"StatusNET":{"Hostname":"tasmota-workshop","IPAddress":"192.0.2.40","Mac":"AA:BB:CC:DD:EE:FF"},"StatusSTS":{"POWER":"ON","Dimmer":40,"HSBColor":"210,67,40","CT":250},"StatusSNS":{"Time":"2026-08-02T12:00:01","ENERGY":{"Power":12.5,"Voltage":121,"Current":0.1}}}"#;

fn response(body: &str) -> Vec<u8> {
    format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes()
}

fn start_server(
    responses: Vec<Vec<u8>>,
) -> (u16, Arc<Mutex<Vec<String>>>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&requests);
    let handle = thread::spawn(move || {
        for payload in responses {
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
                if bytes.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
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

fn config(port: u16, authenticated: bool) -> TasmotaConfig {
    let config = TasmotaConfig::new(
        BridgeId::trusted("tasmota.test"),
        format!("http://127.0.0.1:{port}"),
    )
    .unwrap();
    if authenticated {
        config.with_credentials(VaultRef::trusted("vault:tasmota/workshop"))
    } else {
        config
    }
}

fn grant(runtime: &mut SmartHomeRuntime, principal: &AgentId) {
    let _ = runtime.registry_mut().upsert_capability_grant(
        CapabilityGrant::for_all_smart_home(
            CapabilityGrantId::trusted("grant:tasmota-test"),
            principal.clone(),
            PrivilegeTier::LowRisk,
            "test",
            1_000,
        )
        .with_expiry(20_000),
    );
}

#[test]
fn tasmota_mdns_advertisement_becomes_verified_http_discovery() {
    let advertisement = MdnsAdvertisement::new(
        MDNS_SERVICE_TYPE,
        "tasmota-workshop",
        "tasmota-workshop.local",
        80,
        1_000,
    )
    .unwrap()
    .with_address("192.0.2.40")
    .unwrap()
    .with_txt("md", "tasmota")
    .unwrap()
    .with_txt("id", "AABBCCDDEEFF")
    .unwrap();
    let record = discovery_record(&advertisement).unwrap();
    assert_eq!(record.native_bridge_id, "aabbccddeeff");
    assert_eq!(record.address.as_deref(), Some("http://192.0.2.40:80"));
    assert_eq!(record.confidence, DiscoveryConfidence::Verified);

    let other =
        MdnsAdvertisement::new(MDNS_SERVICE_TYPE, "printer", "printer.local", 80, 1_000)
            .unwrap();
    assert!(discovery_record(&other).is_err());
}

#[test]
fn real_tcp_authenticated_inspection_installs_light_and_sensor() {
    let (port, requests, handle) = start_server(vec![response(SNAPSHOT)]);
    let client = TasmotaClient::new(
        config(port, true),
        Some(TasmotaCredentials::new("admin", "s e c r e t").unwrap()),
        TasmotaLanTransport::default(),
    )
    .unwrap();
    let mut integration = TasmotaRuntimeIntegration::new(client);
    let principal = AgentId::trusted("agent:tasmota-read");
    let mut runtime = SmartHomeRuntime::new();
    grant(&mut runtime, &principal);
    let installed = integration
        .inspect_and_install_authorized(&mut runtime, principal, 5_000)
        .unwrap();
    handle.join().unwrap();
    assert_eq!(installed.entity_ids.len(), 2);
    let light = runtime
        .registry()
        .entity(&EntityId::trusted("tasmota:aa-bb-cc-dd-ee-ff:output:1"))
        .unwrap();
    assert_eq!(light.kind, EntityKind::Light);
    assert_eq!(light.capabilities.len(), 4);
    let bridge = runtime.registry().bridge(&installed.bridge_id).unwrap();
    assert_eq!(
        bridge.auth_ref.as_ref().map(VaultRef::as_str),
        Some("vault:tasmota/workshop")
    );
    assert!(!format!("{runtime:?}").contains("s e c r e t"));
    let request = &requests.lock().unwrap()[0];
    assert!(request.contains("user=admin"));
    assert!(request.contains("password=s%20e%20c%20r%20e%20t"));
    assert!(request.contains("cmnd=Status%200"));
}

#[test]
fn authorized_color_command_crosses_http_and_confirms_state() {
    let (port, requests, handle) = start_server(vec![
        response(SNAPSHOT),
        response(r#"{"HSBColor":"210,67,40"}"#),
        response(VERIFIED),
    ]);
    let client =
        TasmotaClient::new(config(port, false), None, TasmotaLanTransport::default()).unwrap();
    let mut integration = TasmotaRuntimeIntegration::new(client);
    let principal = AgentId::trusted("agent:tasmota-command");
    let mut runtime = SmartHomeRuntime::new();
    grant(&mut runtime, &principal);
    let installed = integration
        .inspect_and_install_authorized(&mut runtime, principal.clone(), 5_000)
        .unwrap();
    let entity_id = installed
        .entity_ids
        .iter()
        .find(|id| id.as_str().ends_with("output:1"))
        .unwrap()
        .clone();
    let result = integration
        .dispatch_command(
            &mut runtime,
            principal,
            RuntimeCommandToolRequest::new(
                entity_id.clone(),
                CommandType::SetColor,
                Value::Array(vec![
                    Value::Integer(84),
                    Value::Integer(170),
                    Value::Integer(255),
                ]),
            ),
            6_000,
        )
        .unwrap();
    handle.join().unwrap();
    assert_eq!(result.status, smart_home_core::CommandStatus::Accepted);
    let requests = requests.lock().unwrap();
    assert!(requests[1].contains("cmnd=HSBColor%20210%2C67%2C40"));
    assert!(requests[2].contains("cmnd=Status%200"));
    assert_eq!(
        runtime.registry().state(&entity_id).unwrap().confidence,
        StateConfidence::Confirmed
    );
}

#[derive(Debug)]
struct CountingTransport(Arc<AtomicUsize>);

impl TasmotaTransport for CountingTransport {
    fn execute(&mut self, _plan: &LocalHttpRequestPlan) -> Result<Vec<u8>, TasmotaError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(Vec::new())
    }
}

#[test]
fn denied_read_reaches_no_transport_or_credentials() {
    let calls = Arc::new(AtomicUsize::new(0));
    let client = TasmotaClient::new(
        TasmotaConfig::new(BridgeId::trusted("tasmota.denied"), "http://127.0.0.1")
            .unwrap()
            .with_credentials(VaultRef::trusted("vault:tasmota/denied")),
        Some(TasmotaCredentials::new("admin", "secret").unwrap()),
        CountingTransport(Arc::clone(&calls)),
    )
    .unwrap();
    let mut integration = TasmotaRuntimeIntegration::new(client);
    assert!(matches!(
        integration.inspect_and_install_authorized(
            &mut SmartHomeRuntime::new(),
            AgentId::trusted("agent:denied"),
            5_000,
        ),
        Err(TasmotaError::Runtime(_))
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn parser_supports_multiple_relays_and_command_ranges() {
    let value: JsonValue = serde_json::from_str(
        r#"{"Status":{"DeviceName":"Strip","FriendlyName":["One","Two"]},"StatusFWR":{"Version":"1"},"StatusNET":{"Mac":"001122334455"},"StatusSTS":{"POWER1":"ON","POWER2":"OFF"}}"#,
    )
    .unwrap();
    let snapshot = parse_snapshot(&value).unwrap();
    assert_eq!(snapshot.outputs.len(), 2);
    assert!(snapshot.outputs[0].on);
    assert!(!snapshot.outputs[1].on);
    let binding = OutputBinding {
        entity_id: EntityId::trusted("tasmota:test:output:1"),
        index: 1,
        is_light: true,
        brightness: Some(40),
    };
    let request = RuntimeCommandToolRequest::new(
        binding.entity_id.clone(),
        CommandType::SetColorTemperature,
        Value::Integer(250),
    );
    assert_eq!(native_command(&binding, &request).unwrap(), "CT 250");
    assert!(matches!(
        decode_http_response(&response("{}"), 1),
        Err(TasmotaError::ResponseTooLarge { limit: 1 })
    ));
}
