use super::*;
use coding_adventures_vault_sealed_store::InitOptions;
use smart_home_core::{
    Bridge, BridgeTransport, CapabilityGrant, CapabilityGrantId, CapabilityId, IntegrationId,
    PrivilegeTier,
};
use smart_home_runtime::{RuntimePairingSession, SmartHomeRuntime};
use std::sync::Arc;
use storage_core::InMemoryStorageBackend;

const VAULT_NAMESPACE: &str = "smart_home.test.credentials";

struct Fixture {
    journal_backend: InMemoryStorageBackend,
    vault: SealedStore,
    runtime_store: SmartHomeRuntimeStore<InMemoryStorageBackend>,
    runtime_revision: Revision,
    principal_id: AgentId,
}

fn fixture(with_previous: bool, authorized: bool) -> Fixture {
    let vault_backend: Arc<dyn StorageBackend> = Arc::new(InMemoryStorageBackend::new());
    let vault = SealedStore::new(vault_backend);
    vault
        .init(
            b"test-password",
            &InitOptions {
                argon2id_time_cost: 1,
                argon2id_memory_kib: 32,
                argon2id_parallelism: 4,
                salt_override: Some(vec![0x42; 16]),
            },
        )
        .unwrap();
    let principal_id = AgentId::trusted("agent:installer");
    let mut runtime = SmartHomeRuntime::new();
    let mut bridge = Bridge::new(
        BridgeId::trusted("bridge-1"),
        IntegrationId::trusted("hue"),
        BridgeTransport::LanHttp,
    );
    if with_previous {
        let old_ref = VaultRef::trusted("vault://smart-home/test/bridge-1/old");
        vault
            .put(VAULT_NAMESPACE, "bridge-1/old", b"old-secret", None)
            .unwrap();
        bridge.auth_ref = Some(old_ref);
    }
    runtime.upsert_bridge(bridge.clone()).unwrap();
    runtime
        .start_pairing_session(RuntimePairingSession::pending(
            RuntimePairingSessionId::trusted("pairing-1"),
            &bridge,
            principal_id.clone(),
            100,
            1_000,
            Vec::new(),
        ))
        .unwrap();
    if authorized {
        runtime.registry_mut().upsert_capability_grant(
            CapabilityGrant::for_capability(
                CapabilityGrantId::trusted("grant-pair"),
                principal_id.clone(),
                CapabilityId::trusted("smart_home.pair"),
                PrivilegeTier::HumanApproval,
                "test",
                150,
            )
            .with_expiry(900),
        );
    }
    let runtime_store = SmartHomeRuntimeStore::new(InMemoryStorageBackend::new());
    let runtime_revision = runtime_store.save(&runtime, &[], 200).unwrap();
    Fixture {
        journal_backend: InMemoryStorageBackend::new(),
        vault,
        runtime_store,
        runtime_revision,
        principal_id,
    }
}

fn request(fixture: &Fixture, with_previous: bool) -> PairingTransactionRequest {
    let new_location = PairingCredentialLocation::new(
        VaultRef::trusted("vault://smart-home/test/bridge-1/transaction-1"),
        VAULT_NAMESPACE,
        "bridge-1/transaction-1",
    )
    .unwrap();
    let request = PairingTransactionRequest::new(
        "transaction-1",
        fixture.principal_id.clone(),
        BridgeId::trusted("bridge-1"),
        RuntimePairingSessionId::trusted("pairing-1"),
        new_location,
        300,
        fixture.runtime_revision.clone(),
    )
    .unwrap()
    .with_metadata(vec![Metadata::new("integration", "hue")]);
    if with_previous {
        request.with_previous_credential(
            PairingCredentialLocation::new(
                VaultRef::trusted("vault://smart-home/test/bridge-1/old"),
                VAULT_NAMESPACE,
                "bridge-1/old",
            )
            .unwrap(),
        )
    } else {
        request
    }
}

#[test]
fn execute_commits_runtime_cleans_old_credential_and_removes_journal() {
    let fixture = fixture(true, true);
    let coordinator = PairingTransactionCoordinator::new(
        &fixture.journal_backend,
        &fixture.vault,
        &fixture.runtime_store,
    );

    let outcome = coordinator
        .execute(request(&fixture, true), b"new-secret")
        .unwrap();

    let PairingTransactionOutcome::Committed {
        restored,
        previous_vault_ref,
    } = outcome
    else {
        panic!("transaction should commit");
    };
    assert_eq!(
        previous_vault_ref,
        Some(VaultRef::trusted("vault://smart-home/test/bridge-1/old"))
    );
    assert_eq!(
        restored
            .runtime
            .registry()
            .bridge(&BridgeId::trusted("bridge-1"))
            .unwrap()
            .auth_ref,
        Some(VaultRef::trusted(
            "vault://smart-home/test/bridge-1/transaction-1"
        ))
    );
    assert!(fixture
        .vault
        .get(VAULT_NAMESPACE, "bridge-1/old")
        .unwrap()
        .is_none());
    assert_eq!(
        &*fixture
            .vault
            .get(VAULT_NAMESPACE, "bridge-1/transaction-1")
            .unwrap()
            .unwrap()
            .plaintext,
        b"new-secret"
    );
    assert!(fixture
        .journal_backend
        .get(DEFAULT_JOURNAL_NAMESPACE, "transaction-1")
        .unwrap()
        .is_none());
}

#[test]
fn prepared_journal_is_secret_free_and_recovers_an_unacknowledged_vault_write() {
    let fixture = fixture(false, true);
    let coordinator = PairingTransactionCoordinator::new(
        &fixture.journal_backend,
        &fixture.vault,
        &fixture.runtime_store,
    );
    let request = request(&fixture, false);
    let loaded = coordinator.preflight(&request).unwrap();
    coordinator.prepare(&request, &loaded).unwrap();
    let journal = fixture
        .journal_backend
        .get(DEFAULT_JOURNAL_NAMESPACE, "transaction-1")
        .unwrap()
        .unwrap();
    assert!(!journal
        .body
        .windows(b"credential-must-not-appear".len())
        .any(|window| window == b"credential-must-not-appear"));
    fixture
        .vault
        .put_if_absent(
            VAULT_NAMESPACE,
            "bridge-1/transaction-1",
            b"credential-must-not-appear",
        )
        .unwrap();

    let outcome = coordinator.recover("transaction-1").unwrap();

    assert!(matches!(
        outcome,
        PairingTransactionOutcome::Committed { .. }
    ));
    assert!(fixture
        .journal_backend
        .get(DEFAULT_JOURNAL_NAMESPACE, "transaction-1")
        .unwrap()
        .is_none());
}

#[test]
fn pending_transactions_are_discoverable_after_restart() {
    let fixture = fixture(false, true);
    let coordinator = PairingTransactionCoordinator::new(
        &fixture.journal_backend,
        &fixture.vault,
        &fixture.runtime_store,
    );
    let request = request(&fixture, false);
    let loaded = coordinator.preflight(&request).unwrap();
    coordinator.prepare(&request, &loaded).unwrap();

    assert_eq!(
        coordinator.pending_transaction_ids().unwrap(),
        vec!["transaction-1".to_string()]
    );
}

#[test]
fn stale_runtime_revision_rolls_back_new_credential_at_exact_revision() {
    let fixture = fixture(false, true);
    let coordinator = PairingTransactionCoordinator::new(
        &fixture.journal_backend,
        &fixture.vault,
        &fixture.runtime_store,
    );
    let request = request(&fixture, false);
    let loaded = coordinator.preflight(&request).unwrap();
    let journal_revision = coordinator.prepare(&request, &loaded).unwrap();
    let vault_revision = fixture
        .vault
        .put_if_absent(VAULT_NAMESPACE, "bridge-1/transaction-1", b"new-secret")
        .unwrap();
    coordinator
        .record_vault_write("transaction-1", journal_revision, vault_revision)
        .unwrap();
    fixture
        .runtime_store
        .save(&loaded.runtime, &[], 250)
        .unwrap();

    let outcome = coordinator.recover("transaction-1").unwrap();

    assert!(matches!(
        outcome,
        PairingTransactionOutcome::RolledBack { .. }
    ));
    assert!(fixture
        .vault
        .get(VAULT_NAMESPACE, "bridge-1/transaction-1")
        .unwrap()
        .is_none());
}

#[test]
fn recovery_detects_runtime_commit_before_journal_acknowledgement() {
    let fixture = fixture(true, true);
    let coordinator = PairingTransactionCoordinator::new(
        &fixture.journal_backend,
        &fixture.vault,
        &fixture.runtime_store,
    );
    let request = request(&fixture, true);
    let loaded = coordinator.preflight(&request).unwrap();
    let journal_revision = coordinator.prepare(&request, &loaded).unwrap();
    let vault_revision = fixture
        .vault
        .put_if_absent(VAULT_NAMESPACE, "bridge-1/transaction-1", b"new-secret")
        .unwrap();
    coordinator
        .record_vault_write("transaction-1", journal_revision, vault_revision)
        .unwrap();
    let mut runtime = loaded.runtime;
    fixture
        .runtime_store
        .complete_pairing(
            &mut runtime,
            request.principal_id.clone(),
            completion_request(&request),
            &loaded.automation_definitions,
            loaded.automation_state,
            loaded.revision,
        )
        .unwrap();

    let outcome = coordinator.recover("transaction-1").unwrap();

    assert!(matches!(
        outcome,
        PairingTransactionOutcome::Committed { .. }
    ));
    assert!(fixture
        .vault
        .get(VAULT_NAMESPACE, "bridge-1/old")
        .unwrap()
        .is_none());
}

#[test]
fn cleanup_never_deletes_a_replaced_old_record_at_the_wrong_revision() {
    let fixture = fixture(true, true);
    let coordinator = PairingTransactionCoordinator::new(
        &fixture.journal_backend,
        &fixture.vault,
        &fixture.runtime_store,
    );
    let request = request(&fixture, true);
    let loaded = coordinator.preflight(&request).unwrap();
    let journal_revision = coordinator.prepare(&request, &loaded).unwrap();
    let vault_revision = fixture
        .vault
        .put_if_absent(VAULT_NAMESPACE, "bridge-1/transaction-1", b"new-secret")
        .unwrap();
    coordinator
        .record_vault_write("transaction-1", journal_revision, vault_revision)
        .unwrap();
    let mut runtime = loaded.runtime;
    fixture
        .runtime_store
        .complete_pairing(
            &mut runtime,
            request.principal_id.clone(),
            completion_request(&request),
            &loaded.automation_definitions,
            loaded.automation_state,
            loaded.revision,
        )
        .unwrap();
    fixture
        .vault
        .put(VAULT_NAMESPACE, "bridge-1/old", b"replacement-old", None)
        .unwrap();

    let error = coordinator.recover("transaction-1").unwrap_err();

    assert!(matches!(
        error,
        PairingTransactionError::Vault(SealedStoreError::Storage(
            StorageError::Conflict { .. }
        ))
    ));
    assert_eq!(
        &*fixture
            .vault
            .get(VAULT_NAMESPACE, "bridge-1/old")
            .unwrap()
            .unwrap()
            .plaintext,
        b"replacement-old"
    );
    assert_eq!(
        coordinator.pending_transaction_ids().unwrap(),
        vec!["transaction-1".to_string()]
    );
}

#[test]
fn partial_runtime_reference_retains_the_new_credential_and_journal() {
    let fixture = fixture(false, true);
    let coordinator = PairingTransactionCoordinator::new(
        &fixture.journal_backend,
        &fixture.vault,
        &fixture.runtime_store,
    );
    let request = request(&fixture, false);
    let mut loaded = coordinator.preflight(&request).unwrap();
    let journal_revision = coordinator.prepare(&request, &loaded).unwrap();
    let vault_revision = fixture
        .vault
        .put_if_absent(VAULT_NAMESPACE, "bridge-1/transaction-1", b"new-secret")
        .unwrap();
    coordinator
        .record_vault_write("transaction-1", journal_revision, vault_revision)
        .unwrap();
    let mut bridge = loaded
        .runtime
        .registry()
        .bridge(&BridgeId::trusted("bridge-1"))
        .unwrap()
        .clone();
    bridge.auth_ref = Some(request.new_credential.vault_ref.clone());
    loaded.runtime.upsert_bridge(bridge).unwrap();
    fixture
        .runtime_store
        .save(&loaded.runtime, &[], 250)
        .unwrap();

    let error = coordinator.recover("transaction-1").unwrap_err();

    assert!(matches!(error, PairingTransactionError::Invariant(_)));
    assert!(fixture
        .vault
        .get(VAULT_NAMESPACE, "bridge-1/transaction-1")
        .unwrap()
        .is_some());
    assert_eq!(
        coordinator.pending_transaction_ids().unwrap(),
        vec!["transaction-1".to_string()]
    );
}

#[test]
fn authorization_denial_happens_before_journal_or_vault_write() {
    let fixture = fixture(false, false);
    let coordinator = PairingTransactionCoordinator::new(
        &fixture.journal_backend,
        &fixture.vault,
        &fixture.runtime_store,
    );

    let error = coordinator
        .execute(request(&fixture, false), b"must-not-be-written")
        .unwrap_err();

    assert!(matches!(error, PairingTransactionError::Runtime(_)));
    assert!(fixture
        .vault
        .get(VAULT_NAMESPACE, "bridge-1/transaction-1")
        .unwrap()
        .is_none());
    assert!(fixture
        .journal_backend
        .get(DEFAULT_JOURNAL_NAMESPACE, "transaction-1")
        .unwrap()
        .is_none());
}
