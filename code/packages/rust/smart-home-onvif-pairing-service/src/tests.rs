use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use coding_adventures_vault_sealed_store::InitOptions;
use smart_home_core::{
    BridgeTransport, CapabilityGrant, CapabilityGrantId, CapabilityId, Health, PrivilegeTier,
    ProtocolIdentifier,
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
        "smart-home-onvif-pairing-service-{}-{label}-{suffix}",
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
        BridgeId::trusted("onvif-camera-front"),
        IntegrationId::trusted(ONVIF_INTEGRATION_ID),
        BridgeTransport::LanHttp,
    );
    bridge.address = Some("https://camera.local/onvif/device_service".to_string());
    bridge.health = Health::Unpaired;
    bridge.auth_ref = previous;
    bridge.identifiers.push(
        ProtocolIdentifier::new(
            ProtocolFamily::Onvif,
            ENDPOINT_REFERENCE_KIND,
            "urn:uuid:front-camera",
        )
        .unwrap(),
    );
    runtime.upsert_bridge(bridge.clone()).unwrap();
    let principal = AgentId::trusted("operator");
    runtime
        .start_pairing_session(RuntimePairingSession::pending(
            RuntimePairingSessionId::trusted("onvif-pairing-1"),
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
                CapabilityGrantId::trusted("grant-onvif-pairing"),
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

impl OnvifCredentialInput for FixedInput {
    fn take_for_bridge(
        &mut self,
        bridge: &Bridge,
    ) -> Result<OnvifCredentialSecret, OnvifPairingServiceError> {
        assert_eq!(bridge.bridge_id.as_str(), "onvif-camera-front");
        self.calls.fetch_add(1, Ordering::SeqCst);
        OnvifCredentialSecret::new(self.username, self.password)
    }
}

struct ExactVerifier {
    calls: Arc<AtomicUsize>,
}

impl OnvifPairingVerifier for ExactVerifier {
    fn verify(
        &mut self,
        bridge: &Bridge,
        credentials: &OnvifCredentialSecret,
    ) -> Result<VerifiedOnvifCamera, OnvifPairingServiceError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        assert_eq!(
            bridge.address.as_deref(),
            Some("https://camera.local/onvif/device_service")
        );
        assert_eq!(
            exact_endpoint_reference(bridge).unwrap(),
            "urn:uuid:front-camera"
        );
        assert_eq!(credentials.username(), "camera-user");
        assert_eq!(credentials.password(), "camera-password");
        assert_eq!(
            format!("{credentials:?}"),
            "OnvifCredentialSecret([REDACTED])"
        );
        Ok(VerifiedOnvifCamera { profile_count: 2 })
    }
}

type LocalService = OnvifPairingServiceActorState<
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
) -> Result<(LocalService, LocalController), OnvifPairingServiceError> {
    let controller =
        SmartHomeControllerRuntime::restore(LocalFolderStorageBackend::new(runtime_root(root)))
            .expect("test controller must restore");
    let service = OnvifPairingServiceActorState::restore(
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
) -> Result<LocalService, OnvifPairingServiceError> {
    restore_service_with_controller(root, vault, input_calls, verifier_calls)
        .map(|(service, _)| service)
}

fn request(service: &LocalService) -> OnvifPairingRequest {
    OnvifPairingRequest::new(
        RuntimePairingSessionId::trusted("onvif-pairing-1"),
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
    assert_eq!(report.profile_count, 2);
    assert_ne!(service.runtime_revision().unwrap(), initial_revision);
    let committed_runtime = service.runtime().unwrap();
    assert_eq!(
        committed_runtime
            .registry()
            .bridge(&BridgeId::trusted("onvif-camera-front"))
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
            .bridge(&BridgeId::trusted("onvif-camera-front"))
            .unwrap()
            .auth_ref,
        Some(report.vault_ref.clone())
    );
    let record = vault
        .get(
            ONVIF_VAULT_NAMESPACE,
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
        OnvifPairingServiceError::Runtime(_)
    ));
    assert_eq!(input_calls.load(Ordering::SeqCst), 0);
    assert_eq!(verifier_calls.load(Ordering::SeqCst), 0);

    let mut ambiguous = service
        .runtime()
        .unwrap()
        .registry()
        .bridge(&BridgeId::trusted("onvif-camera-front"))
        .unwrap()
        .clone();
    ambiguous.identifiers.push(
        ProtocolIdentifier::new(
            ProtocolFamily::Onvif,
            ENDPOINT_REFERENCE_KIND,
            "urn:uuid:other-camera",
        )
        .unwrap(),
    );
    controller
        .transaction(1_900, |runtime, _| runtime.upsert_bridge(ambiguous))
        .unwrap();
    let current = request(&service);
    assert!(matches!(
        service.pair(current).unwrap_err(),
        OnvifPairingServiceError::InvalidEndpointReference(_)
    ));
    assert_eq!(input_calls.load(Ordering::SeqCst), 0);
    assert_eq!(verifier_calls.load(Ordering::SeqCst), 0);
    assert!(vault
        .list(ONVIF_VAULT_NAMESPACE, Default::default())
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
        OnvifPairingServiceError::InvalidRequest(message)
            if message == "expected runtime revision is stale"
    ));
    assert_eq!(input_calls.load(Ordering::SeqCst), 0);
    assert_eq!(verifier_calls.load(Ordering::SeqCst), 0);
    assert!(vault
        .list(ONVIF_VAULT_NAMESPACE, Default::default())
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
fn actor_message_contains_authority_and_revision_but_no_secret_input() {
    let request = OnvifPairingRequest::new(
        RuntimePairingSessionId::trusted("onvif-pairing-1"),
        AgentId::trusted("operator"),
        Revision::new("runtime-r1").unwrap(),
        2_000,
    );
    let message = request.clone().into_message("scheduler").unwrap();
    assert_eq!(
        OnvifPairingRequest::from_message(&message).unwrap(),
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
        .bridge(&BridgeId::trusted("onvif-camera-front"))
        .unwrap()
        .clone();
    let mut input = OwnerOnlyOnvifCredentialInput::new(
        bridge.bridge_id.clone(),
        &username_path,
        11,
        &password_path,
        15,
    );
    let mut other_bridge = bridge.clone();
    other_bridge.bridge_id = BridgeId::trusted("onvif-camera-other");
    assert!(matches!(
        input.take_for_bridge(&other_bridge).unwrap_err(),
        OnvifPairingServiceError::SecretInput("credential input is bound to another bridge")
    ));
    let secret = input.take_for_bridge(&bridge).unwrap();
    assert_eq!(secret.username(), "camera-user");
    assert_eq!(secret.password(), "camera-password");
    assert!(matches!(
        input.take_for_bridge(&bridge).unwrap_err(),
        OnvifPairingServiceError::SecretInput("credential input was already consumed")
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
    let new_key = format!("onvif-camera-front/{transaction_id}");
    let new_ref = VaultRef::trusted(format!("{ONVIF_VAULT_REF_PREFIX}{new_key}"));
    let request = PairingTransactionRequest::new(
        transaction_id,
        AgentId::trusted("operator"),
        BridgeId::trusted("onvif-camera-front"),
        RuntimePairingSessionId::trusted("onvif-pairing-1"),
        PairingCredentialLocation::new(new_ref, ONVIF_VAULT_NAMESPACE, new_key).unwrap(),
        2_000,
        runtime_revision,
    )
    .unwrap()
    .with_metadata(vec![Metadata::new("onvif.pairing.verified", "true")]);
    match previous {
        Some(previous) => {
            request.with_previous_credential(onvif_credential_location(&previous).unwrap())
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
                transaction_request("onvif-restart", revision, None),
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
            .pairing_session(&RuntimePairingSessionId::trusted("onvif-pairing-1"))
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
        "{ONVIF_VAULT_REF_PREFIX}onvif-camera-front/previous"
    ));
    let old_key = vault_record_key(&old_ref).unwrap().to_string();
    vault
        .put(ONVIF_VAULT_NAMESPACE, &old_key, b"previous-secret", None)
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
        .get(ONVIF_VAULT_NAMESPACE, &old_key)
        .unwrap()
        .is_none());
    assert!(vault
        .get(
            ONVIF_VAULT_NAMESPACE,
            vault_record_key(&report.vault_ref).unwrap(),
        )
        .unwrap()
        .is_some());
    assert_eq!(
        service
            .runtime()
            .unwrap()
            .registry()
            .bridge(&BridgeId::trusted("onvif-camera-front"))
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
        "{ONVIF_VAULT_REF_PREFIX}onvif-camera-front/previous"
    ));
    let old_key = vault_record_key(&old_ref).unwrap().to_string();
    let old_revision = vault
        .put(ONVIF_VAULT_NAMESPACE, &old_key, b"previous-secret", None)
        .unwrap();
    let revision = persist_runtime(&root, &runtime_for_bridge(true, Some(old_ref.clone())));
    let runtime_store =
        SmartHomeRuntimeStore::new(LocalFolderStorageBackend::new(runtime_root(&root)));
    let failing_journal = FailOnPutBackend::new(journal_root(&root), 3);
    assert!(
        PairingTransactionCoordinator::new(&failing_journal, &vault, &runtime_store)
            .execute(
                transaction_request("onvif-cleanup", revision, Some(old_ref)),
                br#"{"schema_version":1,"username":"u","password":"p"}"#,
            )
            .is_err()
    );
    vault
        .put(
            ONVIF_VAULT_NAMESPACE,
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
        Err(OnvifPairingServiceError::Transaction(_))
    ));
    assert_eq!(
        vault
            .get(ONVIF_VAULT_NAMESPACE, &old_key)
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
