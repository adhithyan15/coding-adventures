use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;

use coding_adventures_vault_sealed_store::InitOptions;
use smart_home_core::{
    BridgeTransport, Capability, CapabilityGrant, CapabilityGrantId, CapabilityMode, Device,
    DeviceId, Entity, Health, PrivilegeTier, ProtocolIdentifier, ValueKind,
};
use smart_home_runtime::RuntimePairingSession;
use smart_home_runtime_store::SmartHomeRuntimeStore;
use storage_core::{
    StorageError, StorageLease, StorageListOptions, StoragePage, StoragePutInput,
    StorageRecord, StorageStat,
};
use storage_local_folder::LocalFolderStorageBackend;

use super::*;

static TEST_DIRECTORY_COUNTER: AtomicU64 = AtomicU64::new(0);

fn test_directory(label: &str) -> PathBuf {
    let suffix = TEST_DIRECTORY_COUNTER.fetch_add(1, Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!(
        "smart-home-synology-pairing-service-{}-{label}-{suffix}",
        std::process::id()
    ));
    fs::create_dir_all(&path).unwrap();
    fs::canonicalize(path).unwrap()
}

fn open_vault(root: &Path) -> Arc<SealedStore> {
    let backend: Arc<dyn StorageBackend> = Arc::new(LocalFolderStorageBackend::new(root));
    backend.initialize().unwrap();
    let vault = Arc::new(SealedStore::new(backend));
    vault
        .init(
            b"test-only-vault-password",
            &InitOptions {
                argon2id_time_cost: 1,
                argon2id_memory_kib: 32,
                argon2id_parallelism: 1,
                salt_override: Some(vec![0x31; 16]),
            },
        )
        .unwrap();
    vault
}

fn runtime_for_bridge(authorized: bool, previous: Option<VaultRef>) -> SmartHomeRuntime {
    let mut runtime = SmartHomeRuntime::new();
    let mut bridge = Bridge::new(
        BridgeId::trusted("synology-camera-front"),
        IntegrationId::trusted(INTEGRATION_ID),
        BridgeTransport::LanHttp,
    );
    bridge.address = Some("https://synology.local".to_string());
    bridge.health = Health::Unpaired;
    bridge.auth_ref = previous;
    bridge.identifiers.push(
        ProtocolIdentifier::new(
            ProtocolFamily::Vendor(PROTOCOL_ID.to_string()),
            HTTPS_ENDPOINT_KIND,
            "https://synology.local",
        )
        .unwrap(),
    );
    runtime.upsert_bridge(bridge.clone()).unwrap();
    let principal = AgentId::trusted("operator");
    runtime
        .start_pairing_session(RuntimePairingSession::pending(
            RuntimePairingSessionId::trusted("synology-pairing-1"),
            &bridge,
            principal.clone(),
            1_000,
            30_000,
            vec![Metadata::new("pairing.mode", "explicit_credentials")],
        ))
        .unwrap();
    if authorized {
        runtime
            .registry_mut()
            .upsert_capability_grant(CapabilityGrant::for_capability(
                CapabilityGrantId::trusted("grant-synology-pairing"),
                principal,
                CapabilityId::trusted("smart_home.pair"),
                PrivilegeTier::HumanApproval,
                "test",
                1_000,
            ));
    }
    runtime
}

fn runtime_root(root: &Path) -> PathBuf {
    root.join("runtime")
}

fn journal_root(root: &Path) -> PathBuf {
    root.join("journal")
}

fn persist_runtime(root: &Path, runtime: &SmartHomeRuntime) -> Revision {
    SmartHomeRuntimeStore::new(LocalFolderStorageBackend::new(runtime_root(root)))
        .save(runtime, &[], 1_500)
        .unwrap()
}

struct FixedInput {
    calls: Arc<AtomicUsize>,
    username: &'static str,
    password: &'static str,
}

impl SynologyCredentialInput for FixedInput {
    fn take_for_bridge(
        &mut self,
        bridge: &Bridge,
    ) -> Result<SynologyCredentialSecret, SynologyPairingServiceError> {
        assert_eq!(bridge.bridge_id.as_str(), "synology-camera-front");
        self.calls.fetch_add(1, Ordering::SeqCst);
        SynologyCredentialSecret::new(self.username, self.password)
    }
}

struct ExactVerifier {
    calls: Arc<AtomicUsize>,
}

impl SynologyPairingVerifier for ExactVerifier {
    fn preflight(&self, bridge: &Bridge) -> Result<String, SynologyPairingServiceError> {
        SynologyPairingConnectionTarget::new(
            BridgeId::trusted("synology-camera-front"),
            "synology.local",
            "192.0.2.44:443".parse().unwrap(),
        )?
        .validate(bridge)
    }

    fn verify(
        &mut self,
        bridge: &Bridge,
        credentials: &SynologyCredentialSecret,
        expected_camera_ids: &BTreeSet<u64>,
    ) -> Result<VerifiedSynologyNvr, SynologyPairingServiceError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        assert_eq!(bridge.address.as_deref(), Some("https://synology.local"));
        assert!(expected_camera_ids.is_empty());
        assert_eq!(credentials.username(), "camera-user");
        assert_eq!(credentials.password(), "camera-password");
        assert_eq!(
            format!("{credentials:?}"),
            "SynologyCredentialSecret([REDACTED])"
        );
        Ok(VerifiedSynologyNvr {
            camera_count: 2,
            version: "9.2-11289".to_string(),
        })
    }
}

type LocalService = SynologyPairingServiceActorState<
    FixedInput,
    ExactVerifier,
    LocalFolderStorageBackend,
    LocalFolderStorageBackend,
>;
type LocalController = SmartHomeControllerRuntime<LocalFolderStorageBackend>;

fn restore_service_with_controller(
    root: &Path,
    vault: Arc<SealedStore>,
    input_calls: Arc<AtomicUsize>,
    verifier_calls: Arc<AtomicUsize>,
) -> Result<(LocalService, LocalController), SynologyPairingServiceError> {
    let controller =
        SmartHomeControllerRuntime::restore(LocalFolderStorageBackend::new(runtime_root(root)))
            .expect("test controller must restore");
    let service = SynologyPairingServiceActorState::restore(
        LocalFolderStorageBackend::new(journal_root(root)),
        vault,
        controller.clone(),
        FixedInput {
            calls: input_calls,
            username: "camera-user",
            password: "camera-password",
        },
        ExactVerifier {
            calls: verifier_calls,
        },
    )?;
    Ok((service, controller))
}

fn restore_service(
    root: &Path,
    vault: Arc<SealedStore>,
    input_calls: Arc<AtomicUsize>,
    verifier_calls: Arc<AtomicUsize>,
) -> Result<LocalService, SynologyPairingServiceError> {
    restore_service_with_controller(root, vault, input_calls, verifier_calls)
        .map(|(service, _)| service)
}

fn request(service: &LocalService) -> SynologyPairingRequest {
    SynologyPairingRequest::new(
        RuntimePairingSessionId::trusted("synology-pairing-1"),
        AgentId::trusted("operator"),
        service.runtime_revision().unwrap(),
        2_000,
    )
}

#[test]
fn authorized_pairing_verifies_exact_bridge_and_seals_snapshot_envelope() {
    let root = test_directory("success");
    let vault = open_vault(&root.join("vault"));
    let initial_revision = persist_runtime(&root, &runtime_for_bridge(true, None));
    let input_calls = Arc::new(AtomicUsize::new(0));
    let verifier_calls = Arc::new(AtomicUsize::new(0));
    let (mut service, controller) = restore_service_with_controller(
        &root,
        vault.clone(),
        input_calls.clone(),
        verifier_calls.clone(),
    )
    .unwrap();

    let pairing_request = request(&service);
    let report = service.pair(pairing_request).unwrap().clone();

    assert_eq!(input_calls.load(Ordering::SeqCst), 1);
    assert_eq!(verifier_calls.load(Ordering::SeqCst), 1);
    assert_eq!(report.camera_count, 2);
    assert_ne!(service.runtime_revision().unwrap(), initial_revision);
    let committed_runtime = service.runtime().unwrap();
    assert_eq!(
        committed_runtime
            .registry()
            .bridge(&BridgeId::trusted("synology-camera-front"))
            .unwrap()
            .auth_ref,
        Some(report.vault_ref.clone())
    );
    let central = controller.durable_snapshot().unwrap().unwrap();
    assert_eq!(central.revision, service.runtime_revision().unwrap());
    assert_eq!(
        central
            .runtime
            .registry()
            .bridge(&BridgeId::trusted("synology-camera-front"))
            .unwrap()
            .auth_ref,
        Some(report.vault_ref.clone())
    );
    let record = vault
        .get(
            SYNOLOGY_VAULT_NAMESPACE,
            vault_record_key(&report.vault_ref).unwrap(),
        )
        .unwrap()
        .unwrap();
    let envelope: serde_json::Value = serde_json::from_slice(&record.plaintext).unwrap();
    assert_eq!(envelope["schema_version"], 1);
    assert_eq!(envelope["username"], "camera-user");
    assert_eq!(envelope["password"], "camera-password");
    let durable_text = service
        .runtime()
        .unwrap()
        .registry()
        .events()
        .flat_map(|event| event.metadata.iter())
        .map(|metadata| format!("{}={}", metadata.key, metadata.value))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!durable_text.contains("camera-user"));
    assert!(!durable_text.contains("camera-password"));

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn denial_precedes_secret_input_verification_vault_and_journal_writes() {
    let root = test_directory("denial");
    let vault = open_vault(&root.join("vault"));
    persist_runtime(&root, &runtime_for_bridge(false, None));
    let input_calls = Arc::new(AtomicUsize::new(0));
    let verifier_calls = Arc::new(AtomicUsize::new(0));
    let (mut service, controller) = restore_service_with_controller(
        &root,
        vault.clone(),
        input_calls.clone(),
        verifier_calls.clone(),
    )
    .unwrap();

    let pairing_request = request(&service);
    assert!(matches!(
        service.pair(pairing_request).unwrap_err(),
        SynologyPairingServiceError::Runtime(_)
    ));
    assert_eq!(input_calls.load(Ordering::SeqCst), 0);
    assert_eq!(verifier_calls.load(Ordering::SeqCst), 0);

    let mut ambiguous = service
        .runtime()
        .unwrap()
        .registry()
        .bridge(&BridgeId::trusted("synology-camera-front"))
        .unwrap()
        .clone();
    ambiguous.identifiers.push(
        ProtocolIdentifier::new(
            ProtocolFamily::Vendor(PROTOCOL_ID.to_string()),
            HTTPS_ENDPOINT_KIND,
            "https://other-synology.local",
        )
        .unwrap(),
    );
    controller
        .transaction(1_900, |runtime, _| runtime.upsert_bridge(ambiguous))
        .unwrap();
    let current = request(&service);
    assert!(matches!(
        service.pair(current).unwrap_err(),
        SynologyPairingServiceError::InvalidHttpsEndpoint(_)
    ));
    assert_eq!(input_calls.load(Ordering::SeqCst), 0);
    assert_eq!(verifier_calls.load(Ordering::SeqCst), 0);
    assert!(vault
        .list(SYNOLOGY_VAULT_NAMESPACE, Default::default())
        .unwrap()
        .is_empty());
    assert!(LocalFolderStorageBackend::new(journal_root(&root))
        .list("smart-home-pairing-transactions", Default::default())
        .unwrap()
        .records
        .is_empty());

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn intervening_central_commit_rejects_stale_request_before_external_io() {
    let root = test_directory("central-revision-drift");
    let vault = open_vault(&root.join("vault"));
    persist_runtime(&root, &runtime_for_bridge(true, None));
    let input_calls = Arc::new(AtomicUsize::new(0));
    let verifier_calls = Arc::new(AtomicUsize::new(0));
    let (mut service, controller) = restore_service_with_controller(
        &root,
        vault.clone(),
        input_calls.clone(),
        verifier_calls.clone(),
    )
    .unwrap();
    let stale = request(&service);

    controller.save_snapshot(1_900).unwrap();

    assert!(matches!(
        service.pair(stale).unwrap_err(),
        SynologyPairingServiceError::InvalidRequest(message)
            if message == "expected runtime revision is stale"
    ));
    assert_eq!(input_calls.load(Ordering::SeqCst), 0);
    assert_eq!(verifier_calls.load(Ordering::SeqCst), 0);
    assert!(vault
        .list(SYNOLOGY_VAULT_NAMESPACE, Default::default())
        .unwrap()
        .is_empty());
    assert!(LocalFolderStorageBackend::new(journal_root(&root))
        .list("smart-home-pairing-transactions", Default::default())
        .unwrap()
        .records
        .is_empty());

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn credential_bearing_endpoint_fails_before_secret_input() {
    let root = test_directory("credential-bearing-endpoint");
    let vault = open_vault(&root.join("vault"));
    persist_runtime(&root, &runtime_for_bridge(true, None));
    let input_calls = Arc::new(AtomicUsize::new(0));
    let verifier_calls = Arc::new(AtomicUsize::new(0));
    let (mut service, controller) = restore_service_with_controller(
        &root,
        vault,
        input_calls.clone(),
        verifier_calls.clone(),
    )
    .unwrap();

    let mut embedded_credentials = service
        .runtime()
        .unwrap()
        .registry()
        .bridge(&BridgeId::trusted("synology-camera-front"))
        .unwrap()
        .clone();
    embedded_credentials.address = Some("https://operator:password@synology.local".to_string());
    embedded_credentials.identifiers[0].value =
        "https://operator:password@synology.local".to_string();
    controller
        .transaction(1_900, |runtime, _| {
            runtime.upsert_bridge(embedded_credentials)
        })
        .unwrap();
    let current = request(&service);
    assert!(matches!(
        service.pair(current).unwrap_err(),
        SynologyPairingServiceError::InvalidHttpsEndpoint(_)
    ));
    assert_eq!(input_calls.load(Ordering::SeqCst), 0);
    assert_eq!(verifier_calls.load(Ordering::SeqCst), 0);

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn installed_camera_identity_is_exact_positive_and_unique() {
    let mut runtime = runtime_for_bridge(true, None);
    let bridge = runtime
        .registry()
        .bridge(&BridgeId::trusted("synology-camera-front"))
        .unwrap()
        .clone();
    let device_id = DeviceId::trusted("synology-surveillance:7");
    let entity_id = EntityId::trusted("synology-surveillance:7:camera");
    runtime
        .upsert_device(Device {
            device_id: device_id.clone(),
            bridge_id: bridge.bridge_id.clone(),
            manufacturer: "Synology".to_string(),
            model: "Managed camera".to_string(),
            name: "Front".to_string(),
            serial: None,
            firmware_version: None,
            room_id: None,
            entity_ids: vec![entity_id.clone()],
            identifiers: vec![ProtocolIdentifier::new(
                ProtocolFamily::Vendor(PROTOCOL_ID.to_string()),
                CAMERA_ID_KIND,
                "7",
            )
            .unwrap()],
            health: Health::Online,
            metadata: Vec::new(),
        })
        .unwrap();
    runtime
        .upsert_entity(Entity {
            entity_id: entity_id.clone(),
            device_id: device_id.clone(),
            kind: EntityKind::Camera,
            name: "Front".to_string(),
            capabilities: vec![Capability::new(
                CapabilityId::trusted("camera.snapshot"),
                CapabilityMode::Command,
                ValueKind::Text,
            )],
            state: None,
            metadata: Vec::new(),
        })
        .unwrap();
    assert_eq!(
        installed_camera_ids(&runtime, &bridge).unwrap(),
        BTreeSet::from([7])
    );

    let mut invalid_entity = runtime.registry().entity(&entity_id).unwrap().clone();
    invalid_entity.capabilities.clear();
    runtime.upsert_entity(invalid_entity).unwrap();
    assert!(matches!(
        installed_camera_ids(&runtime, &bridge).unwrap_err(),
        SynologyPairingServiceError::InvalidInstalledCameras(_)
    ));

    let mut invalid = runtime.registry().device(&device_id).unwrap().clone();
    invalid.identifiers[0].value = "0".to_string();
    runtime.upsert_device(invalid).unwrap();
    assert!(matches!(
        installed_camera_ids(&runtime, &bridge).unwrap_err(),
        SynologyPairingServiceError::InvalidInstalledCameras(_)
    ));
}

#[test]
fn camera_correspondence_requires_a_nonempty_exact_installed_set() {
    assert!(validate_camera_correspondence(&BTreeSet::new(), &BTreeSet::new()).is_err());
    assert!(validate_camera_correspondence(&BTreeSet::new(), &BTreeSet::from([2])).is_ok());
    assert!(validate_camera_correspondence(&BTreeSet::from([2]), &BTreeSet::from([2])).is_ok());
    assert!(
        validate_camera_correspondence(&BTreeSet::from([2]), &BTreeSet::from([2, 3])).is_err()
    );
}

#[test]
fn native_verifier_uses_isolated_synology_session_and_exact_camera_inspection() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let server_requests = Arc::clone(&requests);
    let responses = vec![
        r#"{"success":true,"data":{"SYNO.API.Auth":{"path":"auth.cgi","minVersion":1,"maxVersion":6},"SYNO.SurveillanceStation.Info":{"path":"entry.cgi","minVersion":1,"maxVersion":5},"SYNO.SurveillanceStation.Camera":{"path":"entry.cgi","minVersion":1,"maxVersion":9}}}"#,
        r#"{"success":true,"data":{"sid":"secret.sid.value","synotoken":"secret-token"}}"#,
        r#"{"success":true,"data":{"version":{"major":9,"minor":2,"build":11289},"cameraNumber":1,"maxCameraSupport":40,"userPriv":4,"allowSnapshot":true,"allowManualRec":false}}"#,
        r#"{"success":true,"data":{"total":1,"cameras":[{"id":2,"name":"Front","vendor":"Synology","model":"BC500","channel":"1","status":1}]}}"#,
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
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            reader.get_mut().write_all(reply.as_bytes()).unwrap();
        }
    });

    let mut bridge = Bridge::new(
        BridgeId::trusted("synology-camera-front"),
        IntegrationId::trusted(INTEGRATION_ID),
        BridgeTransport::LanHttp,
    );
    bridge.address = Some(format!("http://localhost:{}", address.port()));
    let credentials =
        SynologyCredentialSecret::new("operator name", "secret&password").unwrap();
    let target =
        SynologyPairingConnectionTarget::new(bridge.bridge_id.clone(), "localhost", address)
            .unwrap();
    let verified = NativeSynologyPairingVerifier::new(target)
        .verify(&bridge, &credentials, &BTreeSet::from([2]))
        .unwrap();
    handle.join().unwrap();

    assert_eq!(verified.camera_count, 1);
    assert_eq!(verified.version, "9.2-11289");
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 5);
    assert!(requests[0].0.starts_with("GET /webapi/query.cgi?"));
    assert!(requests[1].0.starts_with("POST /webapi/auth.cgi HTTP/1.1"));
    assert_eq!(
        requests[1].1,
        "api=SYNO.API.Auth&method=login&version=6&account=operator%20name&passwd=secret%26password&session=SurveillanceStation&format=sid&enable_syno_token=yes"
    );
    assert!(requests[2].0.contains("method=GetInfo"));
    assert!(requests[3].0.contains("method=List"));
    assert!(requests[3].0.contains("blPrivilege=true"));
    assert!(requests[4].0.contains("method=logout"));
    assert!(requests[2..]
        .iter()
        .all(|(head, _)| head.contains("_sid=secret.sid.value")
            && head.contains("SynoToken=secret-token")));
    assert!(!format!("{verified:?}").contains("secret.sid.value"));
}

#[test]
fn actor_message_contains_authority_and_revision_but_no_secret_input() {
    let request = SynologyPairingRequest::new(
        RuntimePairingSessionId::trusted("synology-pairing-1"),
        AgentId::trusted("operator"),
        Revision::new("runtime-r1").unwrap(),
        2_000,
    );
    let message = request.clone().into_message("scheduler").unwrap();
    assert_eq!(
        SynologyPairingRequest::from_message(&message).unwrap(),
        request
    );
    let payload = String::from_utf8(message.payload).unwrap();
    assert!(payload.contains("\"principal_id\":\"operator\""));
    assert!(payload.contains("\"expected_runtime_revision\":\"runtime-r1\""));
    assert!(!payload.contains("username"));
    assert!(!payload.contains("password"));
    assert!(!payload.contains("path"));
    assert!(!payload.contains("vault_ref"));
}

#[cfg(unix)]
#[test]
fn owner_only_input_is_exact_length_bridge_bound_and_one_shot() {
    use std::os::unix::fs::PermissionsExt;

    let root = test_directory("owner-input");
    let username_path = root.join("username");
    let password_path = root.join("password");
    fs::write(&username_path, b"camera-user").unwrap();
    fs::write(&password_path, b"camera-password").unwrap();
    fs::set_permissions(&username_path, fs::Permissions::from_mode(0o600)).unwrap();
    fs::set_permissions(&password_path, fs::Permissions::from_mode(0o600)).unwrap();
    let bridge = runtime_for_bridge(true, None)
        .registry()
        .bridge(&BridgeId::trusted("synology-camera-front"))
        .unwrap()
        .clone();
    let mut input = OwnerOnlySynologyCredentialInput::new(
        bridge.bridge_id.clone(),
        &username_path,
        11,
        &password_path,
        15,
    );
    let mut other_bridge = bridge.clone();
    other_bridge.bridge_id = BridgeId::trusted("synology-camera-other");
    assert!(matches!(
        input.take_for_bridge(&other_bridge).unwrap_err(),
        SynologyPairingServiceError::SecretInput("credential input is bound to another bridge")
    ));
    let secret = input.take_for_bridge(&bridge).unwrap();
    assert_eq!(secret.username(), "camera-user");
    assert_eq!(secret.password(), "camera-password");
    assert!(matches!(
        input.take_for_bridge(&bridge).unwrap_err(),
        SynologyPairingServiceError::SecretInput("credential input was already consumed")
    ));
    assert!(!format!("{input:?}").contains(username_path.to_str().unwrap()));

    fs::remove_dir_all(root).unwrap();
}

struct FailOnPutBackend {
    inner: LocalFolderStorageBackend,
    fail_on_put: usize,
    put_count: AtomicUsize,
}

impl FailOnPutBackend {
    fn new(root: PathBuf, fail_on_put: usize) -> Self {
        Self {
            inner: LocalFolderStorageBackend::new(root),
            fail_on_put,
            put_count: AtomicUsize::new(0),
        }
    }
}

impl StorageBackend for FailOnPutBackend {
    fn initialize(&self) -> Result<(), StorageError> {
        self.inner.initialize()
    }

    fn get(&self, namespace: &str, key: &str) -> Result<Option<StorageRecord>, StorageError> {
        self.inner.get(namespace, key)
    }

    fn put(&self, input: StoragePutInput) -> Result<StorageRecord, StorageError> {
        let call = self.put_count.fetch_add(1, Ordering::SeqCst) + 1;
        if call == self.fail_on_put {
            return Err(StorageError::Unavailable {
                message: "injected journal interruption".to_string(),
            });
        }
        self.inner.put(input)
    }

    fn delete(
        &self,
        namespace: &str,
        key: &str,
        if_revision: Option<&Revision>,
    ) -> Result<(), StorageError> {
        self.inner.delete(namespace, key, if_revision)
    }

    fn list(
        &self,
        namespace: &str,
        options: StorageListOptions,
    ) -> Result<StoragePage, StorageError> {
        self.inner.list(namespace, options)
    }

    fn stat(&self, namespace: &str, key: &str) -> Result<Option<StorageStat>, StorageError> {
        self.inner.stat(namespace, key)
    }

    fn acquire_lease(
        &self,
        name: &str,
        ttl_ms: u64,
    ) -> Result<Option<StorageLease>, StorageError> {
        self.inner.acquire_lease(name, ttl_ms)
    }
}

fn transaction_request(
    transaction_id: &str,
    runtime_revision: Revision,
    previous: Option<VaultRef>,
) -> PairingTransactionRequest {
    let new_key = format!("synology-camera-front/{transaction_id}");
    let new_ref = VaultRef::trusted(format!("{SYNOLOGY_VAULT_REF_PREFIX}{new_key}"));
    let request = PairingTransactionRequest::new(
        transaction_id,
        AgentId::trusted("operator"),
        BridgeId::trusted("synology-camera-front"),
        RuntimePairingSessionId::trusted("synology-pairing-1"),
        PairingCredentialLocation::new(new_ref, SYNOLOGY_VAULT_NAMESPACE, new_key).unwrap(),
        2_000,
        runtime_revision,
    )
    .unwrap()
    .with_metadata(vec![Metadata::new("synology.pairing.verified", "true")]);
    match previous {
        Some(previous) => {
            request.with_previous_credential(synology_credential_location(&previous).unwrap())
        }
        None => request,
    }
}

#[test]
fn startup_recovers_runtime_commit_interrupted_before_journal_ack() {
    let root = test_directory("restart-recovery");
    let vault = open_vault(&root.join("vault"));
    let revision = persist_runtime(&root, &runtime_for_bridge(true, None));
    let runtime_store =
        SmartHomeRuntimeStore::new(LocalFolderStorageBackend::new(runtime_root(&root)));
    let failing_journal = FailOnPutBackend::new(journal_root(&root), 3);
    assert!(
        PairingTransactionCoordinator::new(&failing_journal, &vault, &runtime_store)
            .execute(
                transaction_request("synology-restart", revision, None),
                br#"{"schema_version":1,"username":"u","password":"p"}"#,
            )
            .is_err()
    );

    let service = restore_service(
        &root,
        vault,
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
    )
    .unwrap();
    assert_eq!(service.snapshot().recovered_transaction_count, 1);
    assert_eq!(
        service
            .runtime()
            .unwrap()
            .pairing_session(&RuntimePairingSessionId::trusted("synology-pairing-1"))
            .unwrap()
            .status,
        PairingSessionStatus::Completed
    );
    assert!(LocalFolderStorageBackend::new(journal_root(&root))
        .list("smart-home-pairing-transactions", Default::default())
        .unwrap()
        .records
        .is_empty());

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn replacement_commit_removes_the_captured_previous_credential() {
    let root = test_directory("replacement");
    let vault = open_vault(&root.join("vault"));
    let old_ref = VaultRef::trusted(format!(
        "{SYNOLOGY_VAULT_REF_PREFIX}synology-camera-front/previous"
    ));
    let old_key = vault_record_key(&old_ref).unwrap().to_string();
    vault
        .put(SYNOLOGY_VAULT_NAMESPACE, &old_key, b"previous-secret", None)
        .unwrap();
    persist_runtime(&root, &runtime_for_bridge(true, Some(old_ref.clone())));
    let mut service = restore_service(
        &root,
        vault.clone(),
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
    )
    .unwrap();

    let pairing_request = request(&service);
    let report = service.pair(pairing_request).unwrap().clone();

    assert_ne!(report.vault_ref, old_ref);
    assert!(vault
        .get(SYNOLOGY_VAULT_NAMESPACE, &old_key)
        .unwrap()
        .is_none());
    assert!(vault
        .get(
            SYNOLOGY_VAULT_NAMESPACE,
            vault_record_key(&report.vault_ref).unwrap(),
        )
        .unwrap()
        .is_some());
    assert_eq!(
        service
            .runtime()
            .unwrap()
            .registry()
            .bridge(&BridgeId::trusted("synology-camera-front"))
            .unwrap()
            .auth_ref,
        Some(report.vault_ref)
    );

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn replacement_cleanup_is_exact_and_cleanup_drift_blocks_restart() {
    let root = test_directory("cleanup-drift");
    let vault = open_vault(&root.join("vault"));
    let old_ref = VaultRef::trusted(format!(
        "{SYNOLOGY_VAULT_REF_PREFIX}synology-camera-front/previous"
    ));
    let old_key = vault_record_key(&old_ref).unwrap().to_string();
    let old_revision = vault
        .put(SYNOLOGY_VAULT_NAMESPACE, &old_key, b"previous-secret", None)
        .unwrap();
    let revision = persist_runtime(&root, &runtime_for_bridge(true, Some(old_ref.clone())));
    let runtime_store =
        SmartHomeRuntimeStore::new(LocalFolderStorageBackend::new(runtime_root(&root)));
    let failing_journal = FailOnPutBackend::new(journal_root(&root), 3);
    assert!(
        PairingTransactionCoordinator::new(&failing_journal, &vault, &runtime_store)
            .execute(
                transaction_request("synology-cleanup", revision, Some(old_ref)),
                br#"{"schema_version":1,"username":"u","password":"p"}"#,
            )
            .is_err()
    );
    vault
        .put(
            SYNOLOGY_VAULT_NAMESPACE,
            &old_key,
            b"replacement-owned-secret",
            Some(old_revision),
        )
        .unwrap();

    let result = restore_service(
        &root,
        vault.clone(),
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
    );
    assert!(matches!(
        result,
        Err(SynologyPairingServiceError::Transaction(_))
    ));
    assert_eq!(
        vault
            .get(SYNOLOGY_VAULT_NAMESPACE, &old_key)
            .unwrap()
            .unwrap()
            .plaintext
            .as_slice(),
        b"replacement-owned-secret"
    );
    assert_eq!(
        LocalFolderStorageBackend::new(journal_root(&root))
            .list("smart-home-pairing-transactions", Default::default())
            .unwrap()
            .records
            .len(),
        1
    );

    fs::remove_dir_all(root).unwrap();
}
