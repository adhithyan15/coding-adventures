use super::*;
use crate::{encode_signed_audit_event, ApplicationError, CatalogV1};
use coding_adventures_canonical_cbor::{encode, CborValue};
use coding_adventures_vault_pm_audit::{AuditActionV1, AuditEventV1, AuditOutcomeV1};
use coding_adventures_vault_pm_domain::OperationId;
use coding_adventures_vault_pm_format::{DeviceId, ObjectId};

fn keys() -> V1Keys {
    V1Keys::derive(VaultId::new([0x11; 16]), &[0x22; 32]).unwrap()
}

fn randomness() -> ObjectRandomness {
    ObjectRandomness::new([0x33; 32], [0x44; 24], [0x55; 24])
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn key_derivation_is_deterministic_domain_separated_and_redacted() {
    let keys = keys();
    assert_eq!(
        hex(keys.locator_key()),
        "d101b6c82a864a3f089331d6125248c9d0d5481c606895bbba86e5159e18f9fc"
    );
    assert_ne!(keys.locator_key(), keys.local_state_key());
    assert_ne!(keys.local_state_key(), keys.audit_key());
    assert_eq!(keys.vault_id(), VaultId::new([0x11; 16]));
    assert_eq!(format!("{keys:?}"), "V1Keys(<redacted>)");
}

#[test]
fn catalog_object_seals_and_opens_exactly() {
    let keys = keys();
    let randomness = randomness();
    let plaintext = CatalogV1::empty().encode().unwrap();
    let frame = seal_object(&keys, ObjectKind::Catalog, &plaintext, &randomness).unwrap();
    assert_eq!(
        hex(&frame.encode().unwrap()),
        "56504f3100014444444444444444444444444444444444444444444444441b67e22415d0bc3f692497398ebb3872d35da3289ae7cb35ddc51e1b82bdc1d39535f3b6fcd552db76ddb9227a3598145555555555555555555555555555555555555555555555550000000000000007d44c77f95a1d570be73353ddd1f6389c1a46960932b52c"
    );
    assert_eq!(frame.suite, CRYPTO_SUITE_V1);
    assert_ne!(frame.ciphertext, plaintext);
    assert_eq!(
        &*open_object(&keys, ObjectKind::Catalog, &frame).unwrap(),
        &plaintext
    );
    assert_eq!(format!("{randomness:?}"), "ObjectRandomness(<redacted>)");
}

#[test]
fn signed_audit_event_seals_under_its_own_authenticated_kind() {
    let keys = keys();
    let event = AuditEventV1::new(
        keys.vault_id(),
        DeviceId::new([0x66; 16]),
        2,
        OperationId::new([0x77; 32]),
        AuditActionV1::AuditEpochStart,
        AuditOutcomeV1::Succeeded,
        None,
        None,
        None,
        None,
        vec![ObjectId::new([0x88; 32])],
        9,
    )
    .unwrap()
    .sign(&[0x99; 32])
    .unwrap();
    let plaintext = encode_signed_audit_event(&event).unwrap();
    let frame = seal_object(&keys, ObjectKind::AuditEvent, &plaintext, &randomness()).unwrap();
    assert_eq!(
        &*open_object(&keys, ObjectKind::AuditEvent, &frame).unwrap(),
        &plaintext
    );
    assert_eq!(
        open_object(&keys, ObjectKind::Commit, &frame).err(),
        Some(ApplicationError::IntegrityFailure)
    );
}

#[test]
fn local_secret_seals_opens_and_is_identity_bound() {
    let keys = keys();
    let secret = LocalSecretV1::new(
        keys.vault_id(),
        coding_adventures_vault_pm_format::DeviceId::new([0x66; 16]),
        [0x77; 32],
        [0x88; 32],
        [0x99; 32],
    );
    let randomness = LocalSecretRandomness::new([0xaa; 24]);
    let envelope = seal_local_secret(&keys, &secret, &randomness).unwrap();
    assert_eq!(
        hex(&envelope.ciphertext),
        "0b0579aa801c68ba91ec18ab4417c88a223e185be2ba0a63dd072c7a81f84c26fc8fc83155822ad1dfc259f69caabc10424afdbb816e205d2cd75744e04ae6ff23e14300e170124a8f074881ebf80f965a13ae002a53cbc028d36d5ff7470ff9d5fd5489478d8176733076427e14901868e301842608f9952463d4f468e1e1f086447059c85e31ac396dad367a603c2a"
    );
    assert_eq!(open_local_secret(&keys, &envelope).unwrap(), secret);
    assert_eq!(
        format!("{randomness:?}"),
        "LocalSecretRandomness(<redacted>)"
    );

    let other_keys = V1Keys::derive(VaultId::new([0x12; 16]), &[0x22; 32]).unwrap();
    assert_eq!(
        open_local_secret(&other_keys, &envelope).err(),
        Some(ApplicationError::IntegrityFailure)
    );
    let mut tampered = envelope.clone();
    tampered.tag[0] ^= 1;
    assert_eq!(
        open_local_secret(&keys, &tampered).err(),
        Some(ApplicationError::IntegrityFailure)
    );
    let mut unsupported = envelope;
    unsupported.suite = CRYPTO_SUITE_V1 + 1;
    assert_eq!(
        open_local_secret(&keys, &unsupported).err(),
        Some(ApplicationError::Unsupported)
    );
    let wrong_vault = LocalSecretV1::new(
        VaultId::new([0x12; 16]),
        coding_adventures_vault_pm_format::DeviceId::new([0x66; 16]),
        [0x77; 32],
        [0x88; 32],
        [0x99; 32],
    );
    assert_eq!(
        seal_local_secret(&keys, &wrong_vault, &LocalSecretRandomness::new([1; 24])),
        Err(ApplicationError::InvalidInput)
    );
    let mut wipe = LocalSecretRandomness::new([0xbb; 24]);
    wipe.zeroize();
    assert_eq!(wipe.nonce, [0; 24]);
}

#[test]
fn kind_vault_and_tags_are_authenticated() {
    let keys = keys();
    let plaintext = CatalogV1::empty().encode().unwrap();
    let frame = seal_object(&keys, ObjectKind::Catalog, &plaintext, &randomness()).unwrap();
    assert_eq!(
        open_object(&keys, ObjectKind::ItemRevision, &frame).err(),
        Some(ApplicationError::IntegrityFailure)
    );
    let other_keys = V1Keys::derive(VaultId::new([0x12; 16]), &[0x22; 32]).unwrap();
    assert_eq!(
        open_object(&other_keys, ObjectKind::Catalog, &frame).err(),
        Some(ApplicationError::IntegrityFailure)
    );

    let mut bad_wrap = frame.clone();
    bad_wrap.wrap_tag[0] ^= 1;
    assert_eq!(
        open_object(&keys, ObjectKind::Catalog, &bad_wrap).err(),
        Some(ApplicationError::IntegrityFailure)
    );
    let mut bad_payload = frame;
    bad_payload.payload_tag[0] ^= 1;
    assert_eq!(
        open_object(&keys, ObjectKind::Catalog, &bad_payload).err(),
        Some(ApplicationError::IntegrityFailure)
    );
}

#[test]
fn seal_and_open_reject_bad_headers_suites_and_bounds() {
    let keys = keys();
    let randomness = randomness();
    let wrong_kind = encode(&CborValue::Map(vec![
        (CborValue::Unsigned(1), CborValue::Unsigned(1)),
        (
            CborValue::Unsigned(2),
            CborValue::Unsigned(ObjectKind::ItemRevision.code()),
        ),
    ]));
    assert_eq!(
        seal_object(&keys, ObjectKind::Catalog, &wrong_kind, &randomness),
        Err(ApplicationError::IntegrityFailure)
    );
    let wrong_version = encode(&CborValue::Map(vec![
        (CborValue::Unsigned(1), CborValue::Unsigned(2)),
        (
            CborValue::Unsigned(2),
            CborValue::Unsigned(ObjectKind::Catalog.code()),
        ),
    ]));
    assert_eq!(
        seal_object(&keys, ObjectKind::Catalog, &wrong_version, &randomness),
        Err(ApplicationError::Unsupported)
    );

    let plaintext = CatalogV1::empty().encode().unwrap();
    let mut frame = seal_object(&keys, ObjectKind::Catalog, &plaintext, &randomness).unwrap();
    frame.suite = 2;
    assert_eq!(
        open_object(&keys, ObjectKind::Catalog, &frame).err(),
        Some(ApplicationError::Unsupported)
    );
    let oversized = vec![0u8; MAX_PLAINTEXT_BYTES + 1];
    assert_eq!(
        seal_object(&keys, ObjectKind::Catalog, &oversized, &randomness),
        Err(ApplicationError::BoundExceeded)
    );
    let mut oversized_frame = frame;
    oversized_frame.suite = CRYPTO_SUITE_V1;
    oversized_frame.ciphertext = oversized;
    assert_eq!(
        open_object(&keys, ObjectKind::Catalog, &oversized_frame).err(),
        Some(ApplicationError::BoundExceeded)
    );
    assert_eq!(
        seal_object(
            &keys,
            ObjectKind::Catalog,
            &encode(&CborValue::Bool(false)),
            &randomness,
        ),
        Err(ApplicationError::IntegrityFailure)
    );
}

#[test]
fn live_key_and_randomness_containers_can_be_wiped() {
    let mut keys = keys();
    keys.zeroize();
    assert_eq!(keys.locator_key, [0; 32]);
    assert_eq!(keys.object_wrap_key, [0; 32]);
    assert_eq!(keys.local_state_key, [0; 32]);
    assert_eq!(keys.audit_key, [0; 32]);

    let mut randomness = randomness();
    randomness.zeroize();
    assert_eq!(randomness.object_dek, [0; 32]);
    assert_eq!(randomness.wrap_nonce, [0; 24]);
    assert_eq!(randomness.payload_nonce, [0; 24]);
}

#[test]
fn all_object_kind_codes_are_stable() {
    assert_eq!(ObjectKind::ItemRevision.code(), 1);
    assert_eq!(ObjectKind::Catalog.code(), 2);
    assert_eq!(ObjectKind::DeviceCertificate.code(), 3);
    assert_eq!(ObjectKind::Commit.code(), 4);
    assert_eq!(ObjectKind::AuditEvent.code(), 5);
}
