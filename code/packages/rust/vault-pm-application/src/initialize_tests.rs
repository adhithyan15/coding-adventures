use super::*;
use crate::{open_local_secret, ApplicationRepositoryFactory, V1ApplicationRepositoryFactory};
use coding_adventures_argon2id::argon2id;
use coding_adventures_chacha20_poly1305::xchacha20_poly1305_aead_decrypt;
use coding_adventures_ed25519::verify;
use coding_adventures_vault_pm_format::{BootstrapId, BootstrapV1};
use coding_adventures_vault_pm_storage::{
    FaultAction, FaultEffect, FaultInjectingObjectStore, InMemoryObjectStore, StoreError,
    StoreOperation,
};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, Mutex,
};

#[derive(Default)]
struct MemoryLocalStateStore {
    state: Mutex<Option<Vec<u8>>>,
    compare_calls: AtomicUsize,
    fail_compare_call: AtomicUsize,
}

impl MemoryLocalStateStore {
    fn fail_compare_call(&self, call: usize) {
        self.fail_compare_call.store(call, Ordering::SeqCst);
    }

    fn stored(&self) -> Option<Vec<u8>> {
        self.state.lock().unwrap().clone()
    }
}

impl LocalStateStore for MemoryLocalStateStore {
    fn load(
        &self,
        _locator: BootstrapLocator,
    ) -> Result<Option<Vec<u8>>, LocalStateStoreError> {
        Ok(self.stored())
    }

    fn compare_exchange(
        &self,
        _locator: BootstrapLocator,
        expected: Option<&[u8]>,
        replacement: &[u8],
    ) -> Result<(), LocalStateStoreError> {
        let call = self.compare_calls.fetch_add(1, Ordering::SeqCst) + 1;
        if self.fail_compare_call.load(Ordering::SeqCst) == call {
            return Err(LocalStateStoreError::Unavailable);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| LocalStateStoreError::Unavailable)?;
        if state.as_deref() != expected {
            return Err(LocalStateStoreError::ConcurrentHost);
        }
        *state = Some(replacement.to_vec());
        Ok(())
    }
}

#[derive(Default)]
struct MemoryBootstrapStore {
    bootstrap: Mutex<Option<Vec<u8>>>,
    put_calls: AtomicUsize,
    fail_next_put: AtomicBool,
    corrupt_next_read: AtomicBool,
}

impl MemoryBootstrapStore {
    fn fail_next_put(&self) {
        self.fail_next_put.store(true, Ordering::SeqCst);
    }

    fn corrupt_next_read(&self) {
        self.corrupt_next_read.store(true, Ordering::SeqCst);
    }

    fn put_calls(&self) -> usize {
        self.put_calls.load(Ordering::SeqCst)
    }

    fn stored(&self) -> Option<Vec<u8>> {
        self.bootstrap.lock().unwrap().clone()
    }
}

impl BootstrapStore for MemoryBootstrapStore {
    fn load_latest(
        &self,
        _locator: BootstrapLocator,
    ) -> Result<Option<Vec<u8>>, BootstrapStoreError> {
        let mut value = self.stored();
        if self.corrupt_next_read.swap(false, Ordering::SeqCst) {
            if let Some(bytes) = &mut value {
                bytes[0] ^= 1;
            }
        }
        Ok(value)
    }

    fn put_generation(
        &self,
        _locator: BootstrapLocator,
        expected_previous: Option<BootstrapId>,
        exact_bootstrap: &[u8],
    ) -> Result<(), BootstrapStoreError> {
        self.put_calls.fetch_add(1, Ordering::SeqCst);
        if expected_previous.is_some() {
            return Err(BootstrapStoreError::Conflict);
        }
        if self.fail_next_put.swap(false, Ordering::SeqCst) {
            return Err(BootstrapStoreError::Unavailable);
        }
        let mut bootstrap = self
            .bootstrap
            .lock()
            .map_err(|_| BootstrapStoreError::Unavailable)?;
        match &*bootstrap {
            Some(existing) if existing == exact_bootstrap => Ok(()),
            Some(_) => Err(BootstrapStoreError::Conflict),
            None => {
                *bootstrap = Some(exact_bootstrap.to_vec());
                Ok(())
            }
        }
    }

    fn supersede_generation(
        &self,
        _locator: BootstrapLocator,
        _superseded: BootstrapId,
    ) -> Result<(), BootstrapStoreError> {
        // Generation zero never supersedes anything, and this fixture is
        // deliberately single-slot, so the only correct answer here is the
        // refusal `BootstrapStore` requires for the live generation.
        Err(BootstrapStoreError::Conflict)
    }
}

fn fixture_randomness() -> GenerationZeroRandomness {
    let mut bytes = [0; GENERATION_ZERO_RANDOM_BYTES];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = (index as u8).wrapping_mul(17).wrapping_add(1);
    }
    GenerationZeroRandomness::new(bytes)
}

fn fixture_audited_randomness() -> AuditedGenerationZeroRandomness {
    let mut bytes = [0; AUDITED_GENERATION_ZERO_RANDOM_BYTES];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = (index as u8).wrapping_mul(17).wrapping_add(1);
    }
    AuditedGenerationZeroRandomness::new(bytes)
}

fn policy() -> GenerationZeroPolicyV1 {
    GenerationZeroPolicyV1::new(8 * 1024, 1, 1, 1_700_000_000_000).unwrap()
}

fn prepared(passphrase: &[u8]) -> PreparedGenerationZero {
    prepare_generation_zero(
        Zeroizing::new(passphrase.to_vec()),
        policy(),
        fixture_randomness(),
    )
    .unwrap()
}

fn rehydrated(passphrase: &[u8], store: &MemoryLocalStateStore) -> PreparedGenerationZero {
    rehydrate_prepared_init(
        Zeroizing::new(passphrase.to_vec()),
        LocalVaultStateV1::decode(&store.stored().unwrap()).unwrap(),
    )
    .unwrap()
}

#[test]
fn preparation_is_complete_and_immediately_publishable() {
    let prepared = prepare_generation_zero(
        Zeroizing::new(b"correct horse battery staple".to_vec()),
        policy(),
        fixture_randomness(),
    )
    .unwrap();
    assert_eq!(
        format!("{prepared:?}"),
        "PreparedGenerationZero(<redacted>)"
    );
    let exact_state = prepared.owner_state().encode().unwrap();
    assert_eq!(
        LocalVaultStateV1::decode(&exact_state).unwrap(),
        *prepared.owner_state()
    );

    let (locator, state, address, verifier) = prepared.into_parts();
    let LocalVaultStateV1::PreparedInit(journal) = state else {
        panic!("generation zero must be prepared")
    };
    assert_eq!(locator, journal.intended_active().bootstrap_locator());
    let bootstrap = BootstrapV1::decode(journal.bootstrap()).unwrap();
    assert_eq!(bootstrap.generation, 0);
    assert_eq!(bootstrap.kdf.memory_kib, 8 * 1024);
    assert!(verify(
        &bootstrap.signing_preimage().unwrap(),
        bootstrap.signature.as_bytes(),
        bootstrap.authority_public_key.as_bytes(),
    ));

    let derived = Zeroizing::new(
        argon2id(
            b"correct horse battery staple",
            &bootstrap.kdf.salt,
            bootstrap.kdf.iterations,
            bootstrap.kdf.memory_kib,
            bootstrap.kdf.lanes.into(),
            32,
            &Argon2idOptions::default(),
        )
        .unwrap(),
    );
    let mut kek = Zeroizing::new([0; 32]);
    kek.copy_from_slice(&derived);
    let opened_root = Zeroizing::new(
        xchacha20_poly1305_aead_decrypt(
            &bootstrap.passphrase_root_wrap.ciphertext,
            &kek,
            &bootstrap.passphrase_root_wrap.nonce,
            &root_wrap_aad(bootstrap.vault_id),
            &bootstrap.passphrase_root_wrap.tag,
        )
        .unwrap(),
    );
    let mut root_key = Zeroizing::new([0; 32]);
    root_key.copy_from_slice(&opened_root);
    let keys = V1Keys::derive(bootstrap.vault_id, &root_key).unwrap();
    let local_secret =
        open_local_secret(&keys, journal.intended_active().local_secret()).unwrap();
    assert_eq!(local_secret.vault_id(), bootstrap.vault_id);
    assert_eq!(
        local_secret.device_id(),
        journal.intended_active().device_id()
    );

    let factory = V1ApplicationRepositoryFactory::new(InMemoryObjectStore::new());
    let repository = factory.connect(address, Box::new(verifier)).unwrap();
    repository.initialize().unwrap();
    let receipt = repository
        .publish(
            journal.publication().publication(),
            journal.publication().base_heads(),
        )
        .unwrap();
    assert_eq!(receipt.heads(), journal.publication().expected_heads());
}

#[test]
fn audited_preparation_binds_vault_initialize_as_generation_zero_head() {
    let prepared = prepare_audited_generation_zero(
        Zeroizing::new(b"audit first passphrase".to_vec()),
        policy(),
        fixture_audited_randomness(),
    )
    .unwrap();
    let LocalVaultStateV1::PreparedInit(journal) = prepared.owner_state() else {
        panic!("generation zero must be prepared")
    };
    let audit_head = journal.intended_active().audit_event_head().unwrap();
    assert_eq!(journal.publication().audit_event_head(), Some(audit_head));
    assert_eq!(journal.publication().objects().len(), 3);
    assert!(journal
        .publication()
        .objects()
        .iter()
        .any(|frame| frame.id().unwrap() == audit_head));
    let material = unlock_active_material(
        Zeroizing::new(b"audit first passphrase".to_vec()),
        journal.intended_active(),
        journal.bootstrap(),
    )
    .unwrap();
    let audit_frame = journal
        .publication()
        .objects()
        .iter()
        .find(|frame| frame.id().unwrap() == audit_head)
        .unwrap();
    let plaintext = open_object(&material.keys, ObjectKind::AuditEvent, audit_frame).unwrap();
    let signed = crate::decode_signed_audit_event(&plaintext).unwrap();
    assert_eq!(signed.event().device_counter(), 1);
    assert_eq!(signed.event().action(), AuditActionV1::VaultInitialize);
    assert_eq!(signed.event().outcome(), AuditOutcomeV1::Succeeded);
    assert_eq!(signed.event().previous_event(), None);
    assert!(signed.event().basis_heads().is_empty());
    assert_eq!(
        format!("{:?}", fixture_audited_randomness()),
        "AuditedGenerationZeroRandomness(<redacted>)"
    );
}

#[test]
fn preparation_is_deterministic_for_identical_owned_inputs() {
    let first = prepare_generation_zero(
        Zeroizing::new(b"same input".to_vec()),
        policy(),
        fixture_randomness(),
    )
    .unwrap();
    let second = prepare_generation_zero(
        Zeroizing::new(b"same input".to_vec()),
        policy(),
        fixture_randomness(),
    )
    .unwrap();
    assert_eq!(first.bootstrap_locator(), second.bootstrap_locator());
    assert_eq!(first.repository_address(), second.repository_address());
    assert_eq!(
        first.owner_state().encode().unwrap(),
        second.owner_state().encode().unwrap()
    );
}

#[test]
fn persisted_preparation_rehydrates_after_process_loss_and_publishes() {
    let prepared = prepare_generation_zero(
        Zeroizing::new(b"restart-safe passphrase".to_vec()),
        policy(),
        fixture_randomness(),
    )
    .unwrap();
    let locator = prepared.bootstrap_locator();
    let address = prepared.repository_address();
    let exact_state = prepared.owner_state().encode().unwrap();
    drop(prepared);

    let recovered = rehydrate_prepared_init(
        Zeroizing::new(b"restart-safe passphrase".to_vec()),
        LocalVaultStateV1::decode(&exact_state).unwrap(),
    )
    .unwrap();
    assert_eq!(recovered.bootstrap_locator(), locator);
    assert_eq!(recovered.repository_address(), address);
    assert_eq!(recovered.owner_state().encode().unwrap(), exact_state);

    let (_, state, recovered_address, verifier) = recovered.into_parts();
    let LocalVaultStateV1::PreparedInit(journal) = state else {
        panic!("rehydration must retain the prepared journal")
    };
    let factory = V1ApplicationRepositoryFactory::new(InMemoryObjectStore::new());
    let repository = factory
        .connect(recovered_address, Box::new(verifier))
        .unwrap();
    repository.initialize().unwrap();
    let receipt = repository
        .publish(
            journal.publication().publication(),
            journal.publication().base_heads(),
        )
        .unwrap();
    assert_eq!(receipt.heads(), journal.publication().expected_heads());
}

#[test]
fn rehydration_closes_authentication_and_state_failures() {
    let prepared = prepare_generation_zero(
        Zeroizing::new(b"correct passphrase".to_vec()),
        policy(),
        fixture_randomness(),
    )
    .unwrap();
    let state = LocalVaultStateV1::decode(&prepared.owner_state().encode().unwrap()).unwrap();
    let active = match &state {
        LocalVaultStateV1::PreparedInit(journal) => journal.intended_active().clone(),
        _ => panic!("generation zero must be prepared"),
    };

    assert_eq!(
        rehydrate_prepared_init(Zeroizing::new(b"wrong passphrase".to_vec()), state).err(),
        Some(ApplicationError::AuthenticationFailed)
    );
    assert_eq!(
        rehydrate_prepared_init(
            Zeroizing::new(b"correct passphrase".to_vec()),
            LocalVaultStateV1::Active(active),
        )
        .err(),
        Some(ApplicationError::InvalidInput)
    );
}

#[test]
fn rehydration_rejects_local_private_seeds_that_do_not_match_public_identity() {
    let passphrase = b"identity-bound passphrase";
    let prepared = prepare_generation_zero(
        Zeroizing::new(passphrase.to_vec()),
        policy(),
        fixture_randomness(),
    )
    .unwrap();
    let (_, state, _, _) = prepared.into_parts();
    let LocalVaultStateV1::PreparedInit(journal) = state else {
        panic!("generation zero must be prepared")
    };
    let bootstrap = BootstrapV1::decode(journal.bootstrap()).unwrap();
    let root_key = unwrap_root_key(passphrase, &bootstrap).unwrap();
    let keys = V1Keys::derive(bootstrap.vault_id, &root_key).unwrap();
    let active = journal.intended_active();
    let mismatched_secret = LocalSecretV1::new(
        active.vault_id(),
        active.device_id(),
        [0xa1; 32],
        [0xb2; 32],
        [0xc3; 32],
    );
    let mismatched_envelope = seal_local_secret(
        &keys,
        &mismatched_secret,
        &LocalSecretRandomness::new([0xd4; 24]),
    )
    .unwrap();
    let mismatched_active = ActiveStateV1::new(
        active.bootstrap_locator(),
        active.vault_id(),
        active.bootstrap_id(),
        active.authority_fingerprint(),
        active.device_id(),
        active.device_certificate_id(),
        active.device_certificate_frame().clone(),
        mismatched_envelope,
        active.pinned_heads().clone(),
        active.last_device_counter(),
        active.catalog_root(),
    )
    .unwrap();
    let mismatched_state = LocalVaultStateV1::PreparedInit(
        PreparedInitV1::new(
            journal.bootstrap().to_vec(),
            mismatched_active,
            journal.publication().clone(),
        )
        .unwrap(),
    );

    assert_eq!(
        rehydrate_prepared_init(Zeroizing::new(passphrase.to_vec()), mismatched_state).err(),
        Some(ApplicationError::IntegrityFailure)
    );
}

#[test]
fn completion_persists_first_finishes_exactly_and_is_idempotent() {
    let passphrase = b"completion passphrase";
    let initial = prepared(passphrase);
    let expected_active = match initial.owner_state() {
        LocalVaultStateV1::PreparedInit(journal) => journal.intended_active().clone(),
        _ => panic!("generation zero must be prepared"),
    };
    let expected_bootstrap = match initial.owner_state() {
        LocalVaultStateV1::PreparedInit(journal) => journal.bootstrap().to_vec(),
        _ => unreachable!(),
    };
    let local = MemoryLocalStateStore::default();
    let bootstrap = MemoryBootstrapStore::default();
    let factory = V1ApplicationRepositoryFactory::new(InMemoryObjectStore::new());

    let active = complete_generation_zero(initial, &local, &bootstrap, &factory).unwrap();
    assert_eq!(active, expected_active);
    assert_eq!(bootstrap.stored(), Some(expected_bootstrap));
    assert_eq!(
        LocalVaultStateV1::decode(&local.stored().unwrap()).unwrap(),
        LocalVaultStateV1::Active(expected_active.clone())
    );

    let put_calls = bootstrap.put_calls();
    assert_eq!(
        complete_generation_zero(prepared(passphrase), &local, &bootstrap, &factory).unwrap(),
        expected_active
    );
    assert_eq!(bootstrap.put_calls(), put_calls);
}

#[test]
fn completion_performs_no_external_effect_when_prepared_state_is_not_durable() {
    let local = MemoryLocalStateStore::default();
    local.fail_compare_call(1);
    let bootstrap = MemoryBootstrapStore::default();
    let factory = V1ApplicationRepositoryFactory::new(InMemoryObjectStore::new());

    assert_eq!(
        complete_generation_zero(prepared(b"persist-first"), &local, &bootstrap, &factory,)
            .err(),
        Some(ApplicationError::StorageUnavailable)
    );
    assert_eq!(local.stored(), None);
    assert_eq!(bootstrap.put_calls(), 0);
}

#[test]
fn completion_resumes_exactly_after_bootstrap_and_readback_failures() {
    let passphrase = b"bootstrap recovery";
    for corrupt_readback in [false, true] {
        let local = MemoryLocalStateStore::default();
        let bootstrap = MemoryBootstrapStore::default();
        if corrupt_readback {
            bootstrap.corrupt_next_read();
        } else {
            bootstrap.fail_next_put();
        }
        let factory = V1ApplicationRepositoryFactory::new(InMemoryObjectStore::new());

        let error =
            complete_generation_zero(prepared(passphrase), &local, &bootstrap, &factory).err();
        assert_eq!(
            error,
            Some(if corrupt_readback {
                ApplicationError::IntegrityFailure
            } else {
                ApplicationError::StorageUnavailable
            })
        );
        assert!(matches!(
            LocalVaultStateV1::decode(&local.stored().unwrap()).unwrap(),
            LocalVaultStateV1::PreparedInit(_)
        ));

        complete_generation_zero(rehydrated(passphrase, &local), &local, &bootstrap, &factory)
            .unwrap();
        assert!(matches!(
            LocalVaultStateV1::decode(&local.stored().unwrap()).unwrap(),
            LocalVaultStateV1::Active(_)
        ));
    }
}

#[test]
fn completion_recovers_exact_publication_after_provider_failures() {
    let passphrase = b"repository recovery";
    for fault in [
        FaultAction {
            operation: StoreOperation::Initialize,
            effect: FaultEffect::Return(StoreError::Network),
        },
        FaultAction {
            operation: StoreOperation::PutImmutable,
            effect: FaultEffect::CommitPutThenNetwork,
        },
    ] {
        let local = MemoryLocalStateStore::default();
        let bootstrap = MemoryBootstrapStore::default();
        let backend = Arc::new(FaultInjectingObjectStore::new(InMemoryObjectStore::new()));
        backend.enqueue(fault).unwrap();
        let factory = V1ApplicationRepositoryFactory::from_shared(Arc::clone(&backend));

        assert_eq!(
            complete_generation_zero(prepared(passphrase), &local, &bootstrap, &factory,).err(),
            Some(ApplicationError::StorageUnavailable)
        );
        assert!(matches!(
            LocalVaultStateV1::decode(&local.stored().unwrap()).unwrap(),
            LocalVaultStateV1::PreparedInit(_)
        ));

        complete_generation_zero(rehydrated(passphrase, &local), &local, &bootstrap, &factory)
            .unwrap();
        assert_eq!(backend.pending_faults().unwrap(), 0);
        assert!(matches!(
            LocalVaultStateV1::decode(&local.stored().unwrap()).unwrap(),
            LocalVaultStateV1::Active(_)
        ));
    }
}

#[test]
fn completion_recovers_after_active_compare_exchange_failure() {
    let passphrase = b"local commit recovery";
    let local = MemoryLocalStateStore::default();
    local.fail_compare_call(2);
    let bootstrap = MemoryBootstrapStore::default();
    let factory = V1ApplicationRepositoryFactory::new(InMemoryObjectStore::new());

    assert_eq!(
        complete_generation_zero(prepared(passphrase), &local, &bootstrap, &factory,).err(),
        Some(ApplicationError::StorageUnavailable)
    );
    assert!(matches!(
        LocalVaultStateV1::decode(&local.stored().unwrap()).unwrap(),
        LocalVaultStateV1::PreparedInit(_)
    ));

    complete_generation_zero(rehydrated(passphrase, &local), &local, &bootstrap, &factory)
        .unwrap();
    assert!(matches!(
        LocalVaultStateV1::decode(&local.stored().unwrap()).unwrap(),
        LocalVaultStateV1::Active(_)
    ));
}

#[test]
fn completion_rejects_occupied_or_corrupt_local_state_before_external_effects() {
    for (occupied, expected) in [
        (
            prepared(b"different initialization")
                .owner_state()
                .encode()
                .unwrap(),
            ApplicationError::AlreadyInitialized,
        ),
        (vec![0xff], ApplicationError::IntegrityFailure),
    ] {
        let local = MemoryLocalStateStore::default();
        *local.state.lock().unwrap() = Some(occupied);
        let bootstrap = MemoryBootstrapStore::default();
        let factory = V1ApplicationRepositoryFactory::new(InMemoryObjectStore::new());

        assert_eq!(
            complete_generation_zero(
                prepared(b"requested initialization"),
                &local,
                &bootstrap,
                &factory,
            )
            .err(),
            Some(expected)
        );
        assert_eq!(bootstrap.put_calls(), 0);
    }
}

#[test]
fn completion_error_translation_is_closed() {
    assert_eq!(
        [
            BootstrapStoreError::Unavailable,
            BootstrapStoreError::Conflict,
            BootstrapStoreError::Corruption,
        ]
        .map(map_bootstrap_store),
        [
            ApplicationError::StorageUnavailable,
            ApplicationError::IntegrityFailure,
            ApplicationError::IntegrityFailure,
        ]
    );
    assert_eq!(
        [
            LocalStateStoreError::Unavailable,
            LocalStateStoreError::ConcurrentHost,
            LocalStateStoreError::Corruption,
        ]
        .map(map_local_state_store),
        [
            ApplicationError::StorageUnavailable,
            ApplicationError::ConcurrentHost,
            ApplicationError::IntegrityFailure,
        ]
    );
    assert_eq!(
        [
            ApplicationRepositoryError::NotInitialized,
            ApplicationRepositoryError::InvalidInput,
            ApplicationRepositoryError::BoundExceeded,
            ApplicationRepositoryError::StorageUnavailable,
            ApplicationRepositoryError::IntegrityFailure,
        ]
        .map(map_application_repository),
        [
            ApplicationError::NotInitialized,
            ApplicationError::InvalidInput,
            ApplicationError::BoundExceeded,
            ApplicationError::StorageUnavailable,
            ApplicationError::IntegrityFailure,
        ]
    );
}

#[test]
fn policy_randomness_and_diagnostics_are_closed() {
    assert_eq!(
        GenerationZeroPolicyV1::new(1024, 1, 1, 0).err(),
        Some(ApplicationError::InvalidInput)
    );
    let policy = policy();
    assert_eq!(policy.memory_kib(), 8 * 1024);
    assert_eq!(policy.iterations(), 1);
    assert_eq!(policy.lanes(), 1);
    assert_eq!(policy.created_at_ms(), 1_700_000_000_000);
    assert_eq!(
        format!("{policy:?}"),
        "GenerationZeroPolicyV1 { memory_kib: 8192, iterations: 1, lanes: 1, .. }"
    );
    let mut randomness = fixture_randomness();
    assert_eq!(
        format!("{randomness:?}"),
        "GenerationZeroRandomness(<redacted>)"
    );
    randomness.zeroize();
    assert!(randomness.bytes.iter().all(|byte| *byte == 0));
    let mut audited = fixture_audited_randomness();
    assert_eq!(
        format!("{audited:?}"),
        "AuditedGenerationZeroRandomness(<redacted>)"
    );
    audited.zeroize();
    assert!(audited.bytes.iter().all(|byte| *byte == 0));
}
