use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::thread;

use coding_adventures_vault_sealed_store::InitOptions;
use hue_core::HUE_APPLICATION_KEY_HEADER;
use smart_home_core::{
    AgentId, BridgeTransport, CapabilityGrant, CapabilityGrantId, CommandId, CorrelationId,
    PrivilegeTier,
};
use storage_core::{InMemoryStorageBackend, StorageBackend};

use super::*;

const APPLICATION_KEY: &str = "fixture-hue-application-key";
const SNAPSHOT_BODY: &[u8] = br#"{"data":[
    {"id":"bridge-resource-1","type":"bridge","bridge_id":"bridge-1","owner":{"rid":"device-bridge","rtype":"device"}},
    {"id":"device-1","type":"device","metadata":{"name":"Kitchen lamp"},"product_data":{"manufacturer_name":"Signify Netherlands B.V.","model_id":"LCA001","product_name":"Hue color lamp","software_version":"1.116.3"},"services":[{"rid":"light-1","rtype":"light"}]},
    {"id":"light-1","type":"light","metadata":{"name":"Kitchen lamp"},"owner":{"rid":"device-1","rtype":"device"},"on":{"on":false},"dimming":{"brightness":10}}
],"errors":[]}"#;
const COMMAND_BODY: &[u8] = br#"{"data":[{"rid":"light-1","rtype":"light"}],"errors":[]}"#;
const EVENT_BODY: &[u8] = b"id: stream-1\n\
event: update\n\
data: [{\"creationtime\":\"2026-07-30T02:00:00Z\",\"data\":[{\"id\":\"light-1\",\"type\":\"light\",\"on\":{\"on\":true}}],\"id\":\"event-1\",\"type\":\"update\"}]\n\n";

struct QueuedTransport {
    responses: VecDeque<HueHttpResponse>,
}

impl HueTransport for QueuedTransport {
    fn send(&mut self, _request: HueHttpRequest) -> Result<HueHttpResponse, HueClientError> {
        self.responses
            .pop_front()
            .ok_or_else(|| HueClientError::transport("no queued response"))
    }
}

fn open_vault() -> Arc<SealedStore> {
    let backend: Arc<dyn StorageBackend> = Arc::new(InMemoryStorageBackend::new());
    backend.initialize().unwrap();
    let vault = Arc::new(SealedStore::new(backend));
    vault
        .init(
            b"test-password",
            &InitOptions {
                argon2id_time_cost: 1,
                argon2id_memory_kib: 32,
                argon2id_parallelism: 1,
                salt_override: Some(vec![9; 16]),
            },
        )
        .unwrap();
    vault
}

fn runtime_and_vault(address: String) -> (SmartHomeRuntime, Arc<SealedStore>) {
    let vault = open_vault();
    let vault_ref = VaultRef::trusted("vault://smart-home/hue/bridge-1/fixture");
    let credentials =
        HueApplicationCredentials::new(APPLICATION_KEY, Some("client-key".to_string()))
            .unwrap();
    vault
        .put(
            HUE_VAULT_NAMESPACE,
            vault_record_key(&vault_ref).unwrap(),
            &credentials.vault_secret_json(),
            None,
        )
        .unwrap();

    let mut bridge = Bridge::new(
        BridgeId::trusted("bridge-1"),
        IntegrationId::trusted("hue"),
        BridgeTransport::LanHttp,
    );
    bridge.address = Some(address);
    bridge.auth_ref = Some(vault_ref);
    let mut runtime = SmartHomeRuntime::new();
    runtime.upsert_bridge(bridge).unwrap();
    (runtime, vault)
}

fn spawn_bridge(responses: Vec<&'static [u8]>) -> (String, thread::JoinHandle<Vec<Vec<u8>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        let mut requests = Vec::new();
        for response_body in responses {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut request = Vec::new();
            loop {
                let mut line = Vec::new();
                reader.read_until(b'\n', &mut line).unwrap();
                let done = line == b"\r\n";
                request.extend_from_slice(&line);
                if done {
                    break;
                }
            }
            let content_length = request
                .split(|byte| *byte == b'\n')
                .filter_map(|line| std::str::from_utf8(line).ok())
                .find_map(|line| {
                    let (name, value) = line.trim().split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            let mut body = vec![0; content_length];
            reader.read_exact(&mut body).unwrap();
            request.extend_from_slice(&body);
            requests.push(request);

            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                response_body.len()
            );
            let stream = reader.get_mut();
            stream.write_all(response.as_bytes()).unwrap();
            stream.write_all(response_body).unwrap();
            stream.flush().unwrap();
        }
        requests
    });
    (format!("http://{address}"), handle)
}

#[test]
fn real_lan_worker_refreshes_commands_and_applies_event_stream() {
    let (address, server) = spawn_bridge(vec![SNAPSHOT_BODY, COMMAND_BODY, EVENT_BODY]);
    let (runtime, vault) = runtime_and_vault(address);
    let bridge = runtime
        .registry()
        .bridge(&BridgeId::trusted("bridge-1"))
        .unwrap()
        .clone();
    let transport = HueLanTransport::for_bridge(&bridge).unwrap();
    let mut worker =
        HueIntegrationActorState::new(bridge.bridge_id.clone(), runtime, vault, transport);

    let refresh = worker.refresh(1_000).unwrap();
    assert_eq!(refresh.snapshot.total_resources, 3);
    assert_eq!(refresh.devices_upserted, 1);
    assert_eq!(refresh.entities_upserted, 1);

    let principal = AgentId::trusted("agent:lighting");
    let authorization = CommandAuthorization::new(
        principal.clone(),
        vec![CapabilityGrant::for_all_smart_home(
            CapabilityGrantId::trusted("grant-lighting"),
            principal,
            PrivilegeTier::LowRisk,
            "test",
            900,
        )],
    );
    let entity_id = EntityId::trusted("hue.light.bridge-1.light-1");
    let command = DeviceCommand::new(
        CommandId::trusted("command-1"),
        entity_id.clone(),
        CommandType::TurnOn,
        Value::Null,
        "agent:lighting",
        CorrelationId::trusted("correlation-1"),
    )
    .unwrap();
    let command_report = worker
        .dispatch_authorized_command(&authorization, command, 1_100)
        .unwrap();
    assert_eq!(command_report.accepted.status, CommandStatus::Accepted);
    assert_eq!(command_report.completed.status, CommandStatus::Accepted);

    let event_report = worker.poll_events(1_200).unwrap();
    assert_eq!(event_report.updates_received, 1);
    assert_eq!(event_report.events_applied, 1);
    assert_eq!(
        worker
            .runtime()
            .registry()
            .entity(&entity_id)
            .and_then(|entity| entity.state.as_ref())
            .map(|state| &state.value),
        Some(&Value::Object(vec![(
            "light.on_off".to_string(),
            Value::Bool(true),
        )]))
    );

    let requests = server.join().unwrap();
    assert_eq!(requests.len(), 3);
    let request_text = requests
        .iter()
        .map(|request| String::from_utf8_lossy(request))
        .collect::<Vec<_>>();
    assert!(request_text[0].starts_with("GET /clip/v2/resource HTTP/1.1\r\n"));
    assert!(request_text[1].starts_with("PUT /clip/v2/resource/light/light-1 HTTP/1.1\r\n"));
    assert!(request_text[2].starts_with("GET /eventstream/clip/v2 HTTP/1.1\r\n"));
    assert!(request_text
        .iter()
        .all(|request| request
            .contains(&format!("{HUE_APPLICATION_KEY_HEADER}: {APPLICATION_KEY}"))));
    assert!(request_text[1].contains(r#"{"on":{"on":true}}"#));
    assert_eq!(worker.snapshot().failed_count, 0);
    assert_eq!(worker.snapshot().last_success_at_ms, Some(1_200));
    assert!(!format!("{:?}", worker.snapshot()).contains(APPLICATION_KEY));
}

#[test]
fn authorization_rejection_happens_before_vault_or_network_access() {
    let (address, server) = spawn_bridge(Vec::new());
    let (runtime, vault) = runtime_and_vault(address);
    let bridge = runtime
        .registry()
        .bridge(&BridgeId::trusted("bridge-1"))
        .unwrap()
        .clone();
    let transport = HueLanTransport::for_bridge(&bridge).unwrap();
    let mut worker =
        HueIntegrationActorState::new(bridge.bridge_id.clone(), runtime, vault, transport);
    let command = DeviceCommand::new(
        CommandId::trusted("command-denied"),
        EntityId::trusted("missing-entity"),
        CommandType::TurnOn,
        Value::Null,
        "agent:denied",
        CorrelationId::trusted("correlation-denied"),
    )
    .unwrap();
    let authorization = CommandAuthorization::new(AgentId::trusted("agent:denied"), Vec::new());

    let error = worker
        .dispatch_authorized_command(&authorization, command, 1_000)
        .unwrap_err();

    assert!(matches!(error, HueIntegrationError::Runtime(_)));
    assert_eq!(worker.snapshot().failed_count, 1);
    assert_eq!(server.join().unwrap(), Vec::<Vec<u8>>::new());
}

#[test]
fn failed_bridge_command_is_published_and_counted_as_worker_failure() {
    let (runtime, vault) = runtime_and_vault("http://127.0.0.1:9".to_string());
    let transport = QueuedTransport {
        responses: VecDeque::from([
            HueHttpResponse::json(200, SNAPSHOT_BODY.to_vec()),
            HueHttpResponse::json(
                500,
                br#"{"data":[],"errors":[{"description":"bridge busy"}]}"#.to_vec(),
            ),
        ]),
    };
    let mut worker =
        HueIntegrationActorState::new(BridgeId::trusted("bridge-1"), runtime, vault, transport);
    worker.refresh(1_000).unwrap();
    let principal = AgentId::trusted("agent:lighting");
    let authorization = CommandAuthorization::new(
        principal.clone(),
        vec![CapabilityGrant::for_all_smart_home(
            CapabilityGrantId::trusted("grant-lighting"),
            principal,
            PrivilegeTier::LowRisk,
            "test",
            900,
        )],
    );
    let command = DeviceCommand::new(
        CommandId::trusted("command-failed"),
        EntityId::trusted("hue.light.bridge-1.light-1"),
        CommandType::TurnOn,
        Value::Null,
        "agent:lighting",
        CorrelationId::trusted("correlation-failed"),
    )
    .unwrap();

    let report = worker
        .dispatch_authorized_command(&authorization, command, 1_100)
        .unwrap();

    assert_eq!(report.accepted.status, CommandStatus::Accepted);
    assert_eq!(report.completed.status, CommandStatus::Failed);
    assert_eq!(worker.snapshot().failed_count, 1);
    assert!(worker
        .snapshot()
        .last_error
        .as_deref()
        .is_some_and(|message| message.contains("HTTP 500")));
    assert_eq!(
        worker
            .last_command()
            .map(|command| command.completed.status),
        Some(CommandStatus::Failed)
    );
}

#[test]
fn actor_worker_messages_carry_schedule_data_not_credentials() {
    let message = Message::new(
        "scheduler",
        WORKER_REQUEST_CONTENT_TYPE,
        br#"{"action":"poll_events","now_ms":1234}"#.to_vec(),
        None,
    );

    let request = HueWorkerRequest::from_message(&message).unwrap();

    assert_eq!(request.action, HueWorkerAction::PollEvents);
    assert_eq!(request.now_ms, 1_234);
    assert!(!String::from_utf8_lossy(&message.payload).contains(APPLICATION_KEY));
}
