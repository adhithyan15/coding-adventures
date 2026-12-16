use std::fs;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread;

use coding_adventures_vault_sealed_store::InitOptions;
use smart_home_core::{
    AgentId, BridgeTransport, CapabilityGrant, CapabilityGrantId, CapabilityId, Health,
    IntegrationId, Metadata, PrivilegeTier, VaultRef,
};
use smart_home_runtime::RuntimePairingSession;
use smart_home_runtime_store::SmartHomeRuntimeStore;
use storage_core::{
    StorageBackend, StorageError, StorageLease, StorageListOptions, StoragePage,
    StoragePutInput, StorageRecord, StorageStat,
};
use storage_local_folder::LocalFolderStorageBackend;

use super::*;

static TEST_DIRECTORY_COUNTER: AtomicU64 = AtomicU64::new(0);

fn test_directory(label: &str) -> PathBuf {
    let suffix = TEST_DIRECTORY_COUNTER.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!(
        "smart-home-hue-pairing-service-{}-{label}-{suffix}",
        std::process::id()
    ))
}

fn open_vault(root: &Path, password: &[u8]) -> Arc<SealedStore> {
    let backend: Arc<dyn StorageBackend> = Arc::new(LocalFolderStorageBackend::new(root));
    backend.initialize().unwrap();
    let vault = Arc::new(SealedStore::new(backend));
    if vault.status().unwrap().initialized {
        vault.unseal(password).unwrap();
    } else {
        vault
            .init(
                password,
                &InitOptions {
                    argon2id_time_cost: 1,
                    argon2id_memory_kib: 32,
                    argon2id_parallelism: 1,
                    salt_override: Some(vec![7; 16]),
                },
            )
            .unwrap();
    }
    vault
}

fn runtime_for_bridge(
    address: String,
    authorized: bool,
    previous_vault_ref: Option<VaultRef>,
) -> SmartHomeRuntime {
    let mut runtime = SmartHomeRuntime::new();
    let mut bridge = Bridge::new(
        BridgeId::trusted("001788fffeabcdef"),
        IntegrationId::trusted("hue"),
        BridgeTransport::LanHttp,
    );
    bridge.address = Some(address);
    bridge.health = Health::Unpaired;
    bridge.auth_ref = previous_vault_ref;
    runtime.upsert_bridge(bridge.clone()).unwrap();
    let principal_id = AgentId::trusted("operator");
    runtime
        .start_pairing_session(RuntimePairingSession::pending(
            RuntimePairingSessionId::trusted("pairing-1"),
            &bridge,
            principal_id.clone(),
            1_000,
            30_000,
            vec![Metadata::new("pairing.mode", "physical_presence")],
        ))
        .unwrap();
    if authorized {
        runtime
            .registry_mut()
            .upsert_capability_grant(CapabilityGrant::for_capability(
                CapabilityGrantId::trusted("grant-hue-pairing"),
                principal_id,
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

type LocalService<T> =
    HuePairingServiceActorState<T, LocalFolderStorageBackend, LocalFolderStorageBackend>;
type LocalController = SmartHomeControllerRuntime<LocalFolderStorageBackend>;

fn restore_service_with_controller<T: HueRegistrationTransport>(
    root: &Path,
    vault: Arc<SealedStore>,
    transport: T,
) -> Result<(LocalService<T>, LocalController), HuePairingServiceError> {
    let controller =
        SmartHomeControllerRuntime::restore(LocalFolderStorageBackend::new(runtime_root(root)))
            .expect("test controller must restore");
    let service = HuePairingServiceActorState::restore(
        LocalFolderStorageBackend::new(journal_root(root)),
        vault,
        controller.clone(),
        transport,
    )?;
    Ok((service, controller))
}

fn restore_service<T: HueRegistrationTransport>(
    root: &Path,
    vault: Arc<SealedStore>,
    transport: T,
) -> Result<LocalService<T>, HuePairingServiceError> {
    restore_service_with_controller(root, vault, transport).map(|(service, _)| service)
}

fn request<T: HueRegistrationTransport>(
    service: &LocalService<T>,
    completed_at_ms: u64,
) -> HuePairingRequest {
    HuePairingRequest::new(
        RuntimePairingSessionId::trusted("pairing-1"),
        AgentId::trusted("operator"),
        service.runtime_revision().unwrap(),
        "coding-adventures",
        "test-host",
        completed_at_ms,
    )
    .unwrap()
}

fn spawn_registration_server(
    response_body: &'static [u8],
) -> (String, thread::JoinHandle<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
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
                line.trim()
                    .strip_prefix("Content-Length: ")
                    .and_then(|value| value.parse::<usize>().ok())
            })
            .unwrap();
        let mut body = vec![0; content_length];
        reader.read_exact(&mut body).unwrap();
        request.extend_from_slice(&body);
        let stream = reader.get_mut();
        write!(
            stream,
            "HTTP/1.0 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            response_body.len()
        )
        .unwrap();
        stream.write_all(response_body).unwrap();
        stream.flush().unwrap();
        request
    });
    (format!("http://{address}"), handle)
}

#[test]
fn real_lan_registration_seals_credentials_and_completes_runtime_with_only_vault_ref() {
    let root = test_directory("success");
    let password = b"test-only-vault-password";
    let response =
        br#"[{"success":{"username":"raw-application-key","clientkey":"raw-client-key"}}]"#;
    let (address, server) = spawn_registration_server(response);
    let vault = open_vault(&root.join("vault"), password);
    let runtime = runtime_for_bridge(address, true, None);
    let initial_revision = persist_runtime(&root, &runtime);
    let (mut service, controller) = restore_service_with_controller(
        &root,
        vault.clone(),
        HueLanRegistrationTransport::default(),
    )
    .unwrap();
    assert_eq!(service.runtime_revision().unwrap(), initial_revision);

    let pairing_request = request(&service, 2_000);
    let report = service.pair(pairing_request).unwrap().clone();

    let request = String::from_utf8(server.join().unwrap()).unwrap();
    assert!(request.starts_with("POST /api HTTP/1.0\r\n"));
    assert!(request.contains("\"devicetype\":\"coding-adventures#test-host\""));
    assert!(!report.vault_ref.as_str().contains("raw-application-key"));
    assert!(report.client_key_present);

    let committed_runtime = service.runtime().unwrap();
    let bridge = committed_runtime
        .registry()
        .bridge(&BridgeId::trusted("001788fffeabcdef"))
        .unwrap();
    assert_eq!(bridge.auth_ref.as_ref(), Some(&report.vault_ref));
    assert_eq!(bridge.health, Health::Online);
    assert_ne!(service.runtime_revision().unwrap(), initial_revision);
    let central = controller.durable_snapshot().unwrap().unwrap();
    assert_eq!(central.revision, service.runtime_revision().unwrap());
    assert_eq!(
        central
            .runtime
            .registry()
            .bridge(&BridgeId::trusted("001788fffeabcdef"))
            .unwrap()
            .auth_ref
            .as_ref(),
        Some(&report.vault_ref)
    );
    let audit_text = service
        .runtime()
        .unwrap()
        .registry()
        .events()
        .flat_map(|event| event.metadata.iter())
        .map(|metadata| format!("{}={}", metadata.key, metadata.value))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!audit_text.contains("raw-application-key"));
    assert!(!audit_text.contains("raw-client-key"));

    vault.seal();
    drop(service);
    drop(vault);
    let reopened = open_vault(&root.join("vault"), password);
    let key = vault_record_key(&report.vault_ref).unwrap();
    let stored = reopened.get(HUE_VAULT_NAMESPACE, key).unwrap().unwrap();
    let stored_json: serde_json::Value = serde_json::from_slice(&stored.plaintext).unwrap();
    assert_eq!(stored_json["application_key"], "raw-application-key");
    assert_eq!(stored_json["client_key"], "raw-client-key");

    fs::remove_dir_all(root).unwrap();
}

#[derive(Default)]
struct FailingTransport;

impl HueRegistrationTransport for FailingTransport {
    fn execute(
        &mut self,
        _endpoint: &LocalHttpEndpoint,
        _request: &LocalHttpRequestPlan,
    ) -> Result<HueRegistrationResponse, HuePairingTransportError> {
        Err(HuePairingTransportError::Io(io::Error::new(
            io::ErrorKind::ConnectionRefused,
            "fixture refused",
        )))
    }
}

struct SuccessfulTransport;

impl HueRegistrationTransport for SuccessfulTransport {
    fn execute(
        &mut self,
        _endpoint: &LocalHttpEndpoint,
        _request: &LocalHttpRequestPlan,
    ) -> Result<HueRegistrationResponse, HuePairingTransportError> {
        Ok(HueRegistrationResponse {
            status: 200,
            headers: Vec::new(),
            body: br#"[{"success":{"username":"rollback-application-key"}}]"#.to_vec(),
        })
    }
}

#[test]
fn transport_failure_keeps_session_pending_and_writes_no_vault_record() {
    let root = test_directory("failure");
    let password = b"test-only-vault-password";
    let vault = open_vault(&root.join("vault"), password);
    let runtime = runtime_for_bridge("http://127.0.0.1:1".to_string(), true, None);
    persist_runtime(&root, &runtime);
    let mut service = restore_service(&root, vault.clone(), FailingTransport).unwrap();

    let pairing_request = request(&service, 2_000);
    let error = service.pair(pairing_request).unwrap_err();
    assert!(matches!(error, HuePairingServiceError::Transport(_)));
    assert_eq!(service.snapshot().failed_count, 1);
    assert_eq!(
        service
            .runtime()
            .unwrap()
            .pairing_session(&RuntimePairingSessionId::trusted("pairing-1"))
            .unwrap()
            .status,
        PairingSessionStatus::PendingUserPresence
    );
    assert!(vault
        .list(HUE_VAULT_NAMESPACE, Default::default())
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
fn authorization_denial_precedes_transport_vault_and_journal_activity() {
    let root = test_directory("denial");
    let password = b"test-only-vault-password";
    let vault = open_vault(&root.join("vault"), password);
    let runtime = runtime_for_bridge("http://127.0.0.1:80".to_string(), false, None);
    persist_runtime(&root, &runtime);
    let calls = Arc::new(AtomicUsize::new(0));
    let mut service = restore_service(
        &root,
        vault.clone(),
        CountingSuccessfulTransport(calls.clone()),
    )
    .unwrap();

    let pairing_request = request(&service, 2_000);
    assert!(matches!(
        service.pair(pairing_request).unwrap_err(),
        HuePairingServiceError::Runtime(_)
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(vault
        .list(HUE_VAULT_NAMESPACE, Default::default())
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
    let vault = open_vault(&root.join("vault"), b"test-only-vault-password");
    let runtime = runtime_for_bridge("http://127.0.0.1:80".to_string(), true, None);
    persist_runtime(&root, &runtime);
    let calls = Arc::new(AtomicUsize::new(0));
    let (mut service, controller) = restore_service_with_controller(
        &root,
        vault.clone(),
        CountingSuccessfulTransport(calls.clone()),
    )
    .unwrap();
    let stale_request = request(&service, 2_000);

    controller.save_snapshot(1_900).unwrap();

    assert!(matches!(
        service.pair(stale_request).unwrap_err(),
        HuePairingServiceError::InvalidRequest(message)
            if message == "expected runtime revision is stale"
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(vault
        .list(HUE_VAULT_NAMESPACE, Default::default())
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
fn actor_request_round_trips_without_credential_fields() {
    let request = HuePairingRequest::new(
        RuntimePairingSessionId::trusted("pairing-1"),
        AgentId::trusted("operator"),
        Revision::new("runtime-r1").unwrap(),
        "coding-adventures",
        "living-room-host",
        2_000,
    )
    .unwrap();
    let message = request.clone().into_message("scheduler").unwrap();
    assert_eq!(HuePairingRequest::from_message(&message).unwrap(), request);
    let payload = String::from_utf8(message.payload).unwrap();
    assert!(!payload.contains("application_key"));
    assert!(!payload.contains("client_key"));
    assert!(!payload.contains("vault_ref"));
    assert!(payload.contains("\"principal_id\":\"operator\""));
    assert!(payload.contains("\"expected_runtime_revision\":\"runtime-r1\""));
}

struct CountingSuccessfulTransport(Arc<AtomicUsize>);

impl HueRegistrationTransport for CountingSuccessfulTransport {
    fn execute(
        &mut self,
        _endpoint: &LocalHttpEndpoint,
        _request: &LocalHttpRequestPlan,
    ) -> Result<HueRegistrationResponse, HuePairingTransportError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        SuccessfulTransport.execute(_endpoint, _request)
    }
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
    let new_key = format!("001788fffeabcdef/{transaction_id}");
    let new_ref = VaultRef::trusted(format!("{HUE_VAULT_REF_PREFIX}{new_key}"));
    let request = PairingTransactionRequest::new(
        transaction_id,
        AgentId::trusted("operator"),
        BridgeId::trusted("001788fffeabcdef"),
        RuntimePairingSessionId::trusted("pairing-1"),
        PairingCredentialLocation::new(new_ref, HUE_VAULT_NAMESPACE, new_key).unwrap(),
        2_000,
        runtime_revision,
    )
    .unwrap()
    .with_metadata(vec![Metadata::new(
        "hue.pairing.phase",
        "credential_stored",
    )]);
    match previous {
        Some(previous_ref) => {
            request.with_previous_credential(hue_credential_location(&previous_ref).unwrap())
        }
        None => request,
    }
}

#[test]
fn startup_recovers_runtime_commit_interrupted_before_journal_ack() {
    let root = test_directory("restart-recovery");
    let vault = open_vault(&root.join("vault"), b"test-only-vault-password");
    let runtime = runtime_for_bridge("http://127.0.0.1:80".to_string(), true, None);
    let revision = persist_runtime(&root, &runtime);
    let runtime_store =
        SmartHomeRuntimeStore::new(LocalFolderStorageBackend::new(runtime_root(&root)));
    let failing_journal = FailOnPutBackend::new(journal_root(&root), 3);
    let coordinator =
        PairingTransactionCoordinator::new(&failing_journal, &vault, &runtime_store);
    assert!(coordinator
        .execute(
            transaction_request("hue-restart", revision, None),
            b"restart-secret",
        )
        .is_err());

    let service = restore_service(&root, vault.clone(), SuccessfulTransport).unwrap();
    assert_eq!(service.snapshot().recovered_transaction_count, 1);
    assert_eq!(
        service
            .runtime()
            .unwrap()
            .pairing_session(&RuntimePairingSessionId::trusted("pairing-1"))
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
fn startup_rolls_back_interrupted_vault_write_after_runtime_revision_changes() {
    let root = test_directory("stale-revision");
    let vault = open_vault(&root.join("vault"), b"test-only-vault-password");
    let runtime = runtime_for_bridge("http://127.0.0.1:80".to_string(), true, None);
    let revision = persist_runtime(&root, &runtime);
    let runtime_store =
        SmartHomeRuntimeStore::new(LocalFolderStorageBackend::new(runtime_root(&root)));
    let failing_journal = FailOnPutBackend::new(journal_root(&root), 2);
    let coordinator =
        PairingTransactionCoordinator::new(&failing_journal, &vault, &runtime_store);
    assert!(coordinator
        .execute(
            transaction_request("hue-stale", revision, None),
            b"stale-secret",
        )
        .is_err());
    let restored = runtime_store.load().unwrap().unwrap();
    runtime_store
        .save_with_automation_state(
            &restored.runtime,
            &restored.automation_definitions,
            restored.automation_state,
            1_900,
        )
        .unwrap();

    let service = restore_service(&root, vault.clone(), SuccessfulTransport).unwrap();
    assert_eq!(service.snapshot().recovered_transaction_count, 1);
    assert_eq!(
        service
            .runtime()
            .unwrap()
            .pairing_session(&RuntimePairingSessionId::trusted("pairing-1"))
            .unwrap()
            .status,
        PairingSessionStatus::PendingUserPresence
    );
    assert!(vault
        .list(HUE_VAULT_NAMESPACE, Default::default())
        .unwrap()
        .is_empty());

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn replacement_commit_removes_only_the_captured_previous_credential() {
    let root = test_directory("replacement");
    let vault = open_vault(&root.join("vault"), b"test-only-vault-password");
    let old_ref =
        VaultRef::trusted("vault://smart-home/hue/001788fffeabcdef/previous-credential");
    vault
        .put(
            HUE_VAULT_NAMESPACE,
            vault_record_key(&old_ref).unwrap(),
            b"previous-secret",
            None,
        )
        .unwrap();
    let runtime = runtime_for_bridge(
        "http://127.0.0.1:80".to_string(),
        true,
        Some(old_ref.clone()),
    );
    persist_runtime(&root, &runtime);
    let mut service = restore_service(&root, vault.clone(), SuccessfulTransport).unwrap();
    let pairing_request = request(&service, 2_000);
    let report = service.pair(pairing_request).unwrap().clone();

    assert_ne!(report.vault_ref, old_ref);
    assert!(vault
        .get(HUE_VAULT_NAMESPACE, vault_record_key(&old_ref).unwrap(),)
        .unwrap()
        .is_none());
    assert_eq!(
        service
            .runtime()
            .unwrap()
            .registry()
            .bridge(&BridgeId::trusted("001788fffeabcdef"))
            .unwrap()
            .auth_ref,
        Some(report.vault_ref)
    );

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn startup_refuses_cleanup_when_previous_credential_revision_drifted() {
    let root = test_directory("cleanup-drift");
    let vault = open_vault(&root.join("vault"), b"test-only-vault-password");
    let old_ref =
        VaultRef::trusted("vault://smart-home/hue/001788fffeabcdef/previous-credential");
    let old_key = vault_record_key(&old_ref).unwrap().to_string();
    let old_revision = vault
        .put(HUE_VAULT_NAMESPACE, &old_key, b"previous-secret", None)
        .unwrap();
    let runtime = runtime_for_bridge(
        "http://127.0.0.1:80".to_string(),
        true,
        Some(old_ref.clone()),
    );
    let revision = persist_runtime(&root, &runtime);
    let runtime_store =
        SmartHomeRuntimeStore::new(LocalFolderStorageBackend::new(runtime_root(&root)));
    let failing_journal = FailOnPutBackend::new(journal_root(&root), 3);
    let coordinator =
        PairingTransactionCoordinator::new(&failing_journal, &vault, &runtime_store);
    assert!(coordinator
        .execute(
            transaction_request("hue-cleanup", revision, Some(old_ref)),
            b"new-secret",
        )
        .is_err());
    vault
        .put(
            HUE_VAULT_NAMESPACE,
            &old_key,
            b"replacement-owned-secret",
            Some(old_revision),
        )
        .unwrap();

    let recovery_error = match restore_service(&root, vault.clone(), SuccessfulTransport) {
        Ok(_) => panic!("cleanup drift must block actor startup"),
        Err(error) => error,
    };
    assert!(matches!(
        recovery_error,
        HuePairingServiceError::Transaction(_)
    ));
    assert_eq!(
        LocalFolderStorageBackend::new(journal_root(&root))
            .list("smart-home-pairing-transactions", Default::default())
            .unwrap()
            .records
            .len(),
        1
    );
    assert_eq!(
        vault
            .get(HUE_VAULT_NAMESPACE, &old_key)
            .unwrap()
            .unwrap()
            .plaintext
            .as_slice(),
        b"replacement-owned-secret"
    );

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn chunked_registration_response_is_decoded_with_bounds() {
    let response = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n8\r\n[{\"succe\r\n8\r\nss\":{}}]\r\n0\r\n\r\n";
    let decoded = decode_http_response(response, 1024).unwrap();
    assert_eq!(decoded.status, 200);
    assert_eq!(decoded.body, b"[{\"success\":{}}]");
}

#[test]
fn vault_reference_parser_rejects_non_hue_handles() {
    assert_eq!(
        vault_record_key(&VaultRef::trusted("vault://smart-home/hue/bridge/random")),
        Some("bridge/random")
    );
    assert_eq!(
        vault_record_key(&VaultRef::trusted("vault://other/secret")),
        None
    );
}
