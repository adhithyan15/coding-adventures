use super::*;
use coding_adventures_vault_key_custody::{
    fresh_random_key, KeyCustodian, PassphraseCustodian,
};
use storage_core::InMemoryStorageBackend;

fn fast_opts() -> InitOptions {
    // Argon2 at default parameters is 64 MiB × 3 passes — ~180 ms on a
    // laptop per call, and each roundtrip test runs it twice. Tests use
    // the minimum legal parameters so the full suite stays fast.
    InitOptions {
        argon2id_time_cost: 1,
        argon2id_memory_kib: 32, // minimum for parallelism=4 is 4*8=32
        argon2id_parallelism: 4,
        salt_override: Some(vec![0x42u8; 16]),
    }
}

fn new_store() -> (SealedStore, Arc<dyn StorageBackend>) {
    let backend: Arc<dyn StorageBackend> = Arc::new(InMemoryStorageBackend::new());
    backend.initialize().unwrap();
    let store = SealedStore::new(Arc::clone(&backend));
    (store, backend)
}

/// The KEK id the store is unsealed under.
fn active_id(store: &SealedStore) -> String {
    store
        .state
        .lock()
        .unwrap()
        .unsealed
        .as_ref()
        .unwrap()
        .id
        .clone()
}

/// The vault id a KEK id names (F12); panics on a pre-F12 id.
fn vault_of(kek_id: &str) -> [u8; VAULT_ID_BYTES] {
    parse_kek_id(kek_id).unwrap().1.unwrap()
}

fn valid_manifest_metadata() -> JsonValue {
    build_manifest_json(
        MANIFEST_VERSION,
        1,
        32,
        4,
        &[KekEntry {
            id: "kek-1".into(),
            status: "active",
            source: KekSource::PasswordDerived,
            salt: Some(vec![0x42; 16]),
            verifier_nonce: [0; NONCE_LEN],
            verifier_tag: [0; TAG_LEN],
            verifier_ct: vec![0; VERIFIER_PLAINTEXT.len()],
        }],
        0,
        None,
    )
}

fn set_object_field(value: &mut JsonValue, field: &str, replacement: JsonValue) {
    let JsonValue::Object(fields) = value else {
        panic!("expected object");
    };
    let (_, value) = fields.iter_mut().find(|(name, _)| name == field).unwrap();
    *value = replacement;
}

fn set_first_kek_field(value: &mut JsonValue, field: &str, replacement: JsonValue) {
    let JsonValue::Object(fields) = value else {
        panic!("expected manifest object");
    };
    let (_, JsonValue::Array(keks)) =
        fields.iter_mut().find(|(name, _)| name == "keks").unwrap()
    else {
        panic!("expected keks array");
    };
    let JsonValue::Object(first) = keks.first_mut().unwrap() else {
        panic!("expected KEK object");
    };
    let (_, value) = first.iter_mut().find(|(name, _)| name == field).unwrap();
    *value = replacement;
}

fn assert_validation_field(error: SealedStoreError, expected: &str) {
    assert!(matches!(
        error,
        SealedStoreError::Validation { ref field, .. } if field == expected
    ));
}

#[test]
fn init_then_put_get_roundtrip() {
    let (store, _) = new_store();
    store.init(b"hunter2", &fast_opts()).unwrap();
    let rev = store.put("app", "k1", b"hello world", None).unwrap();
    let got = store.get("app", "k1").unwrap().unwrap();
    assert_eq!(&*got.plaintext, b"hello world");
    assert_eq!(got.revision, rev);
}

#[test]
fn injected_kek_roundtrips_across_store_instances() {
    let (store, backend) = new_store();
    let root_kek = [0xA5; KEY_LEN];
    store.init_with_kek(&root_kek).unwrap();
    store
        .put("passwords", "example.com", b"secret", None)
        .unwrap();
    drop(store);

    let reopened = SealedStore::new(Arc::clone(&backend));
    reopened.unseal_with_kek(&root_kek).unwrap();
    assert_eq!(
        &*reopened
            .get("passwords", "example.com")
            .unwrap()
            .unwrap()
            .plaintext,
        b"secret"
    );
}

#[test]
fn custody_wrapped_root_kek_composes_with_injected_seam() {
    let (store, backend) = new_store();
    let label = b"vault-pm/root-kek".to_vec();
    let custodian = PassphraseCustodian::with_params(b"correct horse", 1, 32, 4).unwrap();
    let root_kek = fresh_random_key().unwrap();
    let wrapped = custodian.wrap(&label, &root_kek).unwrap();

    store.init_with_kek(&root_kek).unwrap();
    store.put("items", "item-1", b"credential", None).unwrap();
    drop(root_kek);
    drop(store);

    let reopened = SealedStore::new(Arc::clone(&backend));
    let unwrapped = custodian.unwrap(&label, &wrapped).unwrap();
    reopened.unseal_with_kek(&unwrapped).unwrap();
    drop(unwrapped);
    assert_eq!(
        &*reopened.get("items", "item-1").unwrap().unwrap().plaintext,
        b"credential"
    );
}

#[test]
fn injected_and_password_unseal_paths_are_isolated() {
    let (store, backend) = new_store();
    let root_kek = [0xA5; KEY_LEN];
    store.init_with_kek(&root_kek).unwrap();
    store.seal();

    assert!(matches!(
        store.unseal_with_kek(&[0x5A; KEY_LEN]),
        Err(SealedStoreError::InvalidKek)
    ));
    assert!(matches!(
        store.unseal(b"not-a-kek"),
        Err(SealedStoreError::BadPassword)
    ));

    let manifest = backend
        .get(RESERVED_NAMESPACE, MANIFEST_KEY)
        .unwrap()
        .unwrap();
    let parsed = Manifest::parse(&manifest.metadata).unwrap();
    assert_eq!(parsed.keks[0].source, KekSource::Injected);
    assert!(parsed.keks[0].salt.is_none());
}

#[test]
fn injected_unseal_rejects_password_derived_manifest() {
    let (store, _) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.seal();
    assert!(matches!(
        store.unseal_with_kek(&[0xA5; KEY_LEN]),
        Err(SealedStoreError::InvalidKek)
    ));
    store.unseal(b"pw").unwrap();
}

#[test]
fn legacy_manifest_without_source_defaults_to_password_derived() {
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    let manifest = backend
        .get(RESERVED_NAMESPACE, MANIFEST_KEY)
        .unwrap()
        .unwrap();
    let mut metadata = match manifest.metadata.clone() {
        JsonValue::Object(fields) => fields,
        _ => panic!("bad manifest"),
    };
    for (_, value) in metadata.iter_mut().filter(|(key, _)| key == "keks") {
        if let JsonValue::Array(entries) = value {
            for entry in entries {
                if let JsonValue::Object(fields) = entry {
                    fields.retain(|(key, _)| key != "source");
                }
            }
        }
    }
    let update = StoragePutInput::new(
        RESERVED_NAMESPACE.to_string(),
        MANIFEST_KEY.to_string(),
        MANIFEST_CONTENT_TYPE.to_string(),
        JsonValue::Object(metadata),
        Vec::new(),
    )
    .unwrap()
    .with_if_revision(Some(manifest.revision));
    backend.put(update).unwrap();

    let reopened = SealedStore::new(Arc::clone(&backend));
    reopened.unseal(b"pw").unwrap();
}

#[test]
fn seal_blocks_data_plane() {
    let (store, _) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("a", "b", b"x", None).unwrap();
    store.seal();
    assert!(store.is_sealed());
    assert!(matches!(store.get("a", "b"), Err(SealedStoreError::Sealed)));
    store.unseal(b"pw").unwrap();
    assert_eq!(&*store.get("a", "b").unwrap().unwrap().plaintext, b"x");
}

#[test]
fn status_tracks_manifest_namespaces_and_kek_history() {
    let (store, _) = new_store();
    assert_eq!(
        store.status().unwrap(),
        SealedStoreStatus {
            initialized: false,
            sealed: true,
            active_kek_id: None,
            kek_entries: 0,
            retired_keks: 0,
            registered_namespaces: 0,
        }
    );

    store.init(b"pw", &fast_opts()).unwrap();
    let first = active_id(&store);
    assert_eq!(parse_kek_id(&first).unwrap().0, 1);
    assert_eq!(
        store.status().unwrap(),
        SealedStoreStatus {
            initialized: true,
            sealed: false,
            active_kek_id: Some(first.clone()),
            kek_entries: 1,
            retired_keks: 0,
            registered_namespaces: 0,
        }
    );

    store.put("alpha", "k1", b"one", None).unwrap();
    store.put("beta", "k2", b"two", None).unwrap();
    store.seal();
    assert_eq!(
        store.status().unwrap(),
        SealedStoreStatus {
            initialized: true,
            sealed: true,
            active_kek_id: Some(first.clone()),
            kek_entries: 1,
            retired_keks: 0,
            registered_namespaces: 2,
        }
    );

    let rotation = store.rotate_kek(b"pw", b"new-pw").unwrap();
    assert_eq!(
        store.status().unwrap(),
        SealedStoreStatus {
            initialized: true,
            sealed: false,
            active_kek_id: Some(rotation.new_kek_id),
            kek_entries: 2,
            retired_keks: 1,
            registered_namespaces: 2,
        }
    );
}

#[test]
fn wrong_password_is_rejected() {
    let (store, backend) = new_store();
    store.init(b"correct", &fast_opts()).unwrap();
    let store2 = SealedStore::new(Arc::clone(&backend));
    assert!(matches!(
        store2.unseal(b"wrong"),
        Err(SealedStoreError::BadPassword)
    ));
}

#[test]
fn corrupt_body_is_detected() {
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "k", b"secret", None).unwrap();

    // Flip a bit in the ciphertext body, preserving metadata.
    let rec = backend.get("ns", "k").unwrap().unwrap();
    let mut bad_body = rec.body.clone();
    bad_body[0] ^= 0x01;
    let put = StoragePutInput::new(
        "ns".to_string(),
        "k".to_string(),
        SEALED_CONTENT_TYPE.to_string(),
        rec.metadata.clone(),
        bad_body,
    )
    .unwrap()
    .with_if_revision(Some(rec.revision));
    backend.put(put).unwrap();

    assert!(matches!(
        store.get("ns", "k"),
        Err(SealedStoreError::Tamper { .. })
    ));
}

#[test]
fn swap_bodies_between_records_is_detected() {
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "a", b"aaaa", None).unwrap();
    store.put("ns", "b", b"bbbb", None).unwrap();

    let ra = backend.get("ns", "a").unwrap().unwrap();
    let rb = backend.get("ns", "b").unwrap().unwrap();

    // Copy a's body onto b (keeping b's metadata — bound to (ns,b)).
    let put = StoragePutInput::new(
        "ns".to_string(),
        "b".to_string(),
        SEALED_CONTENT_TYPE.to_string(),
        rb.metadata.clone(),
        ra.body.clone(),
    )
    .unwrap()
    .with_if_revision(Some(rb.revision));
    backend.put(put).unwrap();

    assert!(matches!(
        store.get("ns", "b"),
        Err(SealedStoreError::Tamper { .. })
    ));
}

#[test]
fn rewriting_address_in_metadata_is_detected() {
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "a", b"body-a", None).unwrap();
    store.put("ns", "b", b"body-b", None).unwrap();

    let ra = backend.get("ns", "a").unwrap().unwrap();
    let rb_rev = backend.get("ns", "b").unwrap().unwrap().revision;
    let put = StoragePutInput::new(
        "ns".to_string(),
        "b".to_string(),
        SEALED_CONTENT_TYPE.to_string(),
        ra.metadata.clone(),
        ra.body.clone(),
    )
    .unwrap()
    .with_if_revision(Some(rb_rev));
    backend.put(put).unwrap();

    assert!(matches!(
        store.get("ns", "b"),
        Err(SealedStoreError::Tamper { .. })
    ));
}

#[test]
fn double_init_is_rejected() {
    let (store, _) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    assert!(matches!(
        store.init(b"pw", &fast_opts()),
        Err(SealedStoreError::AlreadyInitialized)
    ));
    assert!(matches!(
        store.init_with_kek(&[0xA5; KEY_LEN]),
        Err(SealedStoreError::AlreadyInitialized)
    ));

    let (store, _) = new_store();
    store.init_with_kek(&[0xA5; KEY_LEN]).unwrap();
    assert!(matches!(
        store.init(b"pw", &fast_opts()),
        Err(SealedStoreError::AlreadyInitialized)
    ));
}

#[test]
fn ops_before_init_fail() {
    let (store, _) = new_store();
    assert!(matches!(
        store.unseal(b"pw"),
        Err(SealedStoreError::NotInitialized)
    ));
    assert!(matches!(
        store.get("ns", "k"),
        Err(SealedStoreError::Sealed)
    ));
    assert!(matches!(
        store.unseal_with_kek(&[0xA5; KEY_LEN]),
        Err(SealedStoreError::NotInitialized)
    ));
}

#[test]
fn reserved_namespace_is_rejected() {
    let (store, _) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    let err = store.put(RESERVED_NAMESPACE, "x", b"y", None).unwrap_err();
    assert!(matches!(err, SealedStoreError::Validation { .. }));
}

#[test]
fn stale_if_revision_yields_conflict() {
    let (store, _) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    let _rev1 = store.put("ns", "k", b"v1", None).unwrap();
    let rev2 = store.put("ns", "k", b"v2", None).unwrap();
    let _rev3 = store.put("ns", "k", b"v3", Some(rev2.clone())).unwrap();
    let err = store.put("ns", "k", b"v4", Some(rev2)).unwrap_err();
    assert!(matches!(
        err,
        SealedStoreError::Storage(StorageError::Conflict { .. })
    ));
}

#[test]
fn put_if_absent_never_overwrites_an_existing_record() {
    let (store, _) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    let revision = store.put_if_absent("ns", "k", b"original").unwrap();

    let error = store.put_if_absent("ns", "k", b"replacement").unwrap_err();

    assert!(matches!(
        error,
        SealedStoreError::Storage(StorageError::Conflict { .. })
    ));
    let record = store.get("ns", "k").unwrap().unwrap();
    assert_eq!(record.revision, revision);
    assert_eq!(&*record.plaintext, b"original");
}

#[test]
fn empty_plaintext_roundtrip() {
    let (store, _) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "e", b"", None).unwrap();
    let got = store.get("ns", "e").unwrap().unwrap();
    assert!(got.plaintext.is_empty());
}

#[test]
fn large_plaintext_roundtrip() {
    let (store, _) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    let big = vec![0xACu8; 256 * 1024]; // 256 KiB
    store.put("ns", "big", &big, None).unwrap();
    let got = store.get("ns", "big").unwrap().unwrap();
    assert_eq!(&*got.plaintext, &big[..]);
}

#[test]
fn delete_removes_record() {
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "k", b"v", None).unwrap();
    store.delete("ns", "k", None).unwrap();
    assert!(backend.get("ns", "k").unwrap().is_none());
}

#[test]
fn delete_requires_unseal() {
    let (store, _) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "k", b"v", None).unwrap();
    store.seal();
    assert!(matches!(
        store.delete("ns", "k", None),
        Err(SealedStoreError::Sealed)
    ));
}

#[test]
fn list_returns_stats_without_decrypting() {
    let (store, _) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "a", b"aa", None).unwrap();
    store.put("ns", "b", b"bbbbbbbb", None).unwrap();
    let stats = store
        .list(
            "ns",
            StorageListOptions {
                prefix: None,
                recursive: true,
                page_size: Some(10),
                cursor: None,
            },
        )
        .unwrap();
    assert_eq!(stats.len(), 2);
    for s in &stats {
        assert_eq!(s.kek_id, active_id(&store));
        assert!(s.ciphertext_len > 0);
    }
}

#[test]
fn list_page_keeps_the_backend_cursor() {
    let (store, _) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    for key in ["a", "b", "c"] {
        store.put("ns", key, b"v", None).unwrap();
    }
    let page = |cursor| {
        store
            .list_page(
                "ns",
                StorageListOptions {
                    prefix: None,
                    recursive: false,
                    page_size: Some(2),
                    cursor,
                },
            )
            .unwrap()
    };
    let first = page(None);
    assert_eq!(first.records.len(), 2);
    assert_eq!(first.next_cursor.as_deref(), Some("b"));
    let second = page(first.next_cursor);
    assert_eq!(second.records.len(), 1);
    assert_eq!(second.records[0].key, "c");
    assert_eq!(second.next_cursor, None);

    store.seal();
    assert!(matches!(
        store.list_page("ns", StorageListOptions::default()),
        Err(SealedStoreError::Sealed)
    ));
}

#[test]
fn summarize_returns_redacted_envelope_metadata() {
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    let secret = b"super-secret-value-that-must-not-appear-in-debug";
    let rev = store.put("ns", "k", secret, None).unwrap();

    let summary = store.summarize("ns", "k").unwrap().unwrap();
    assert_eq!(summary.namespace, "ns");
    assert_eq!(summary.key, "k");
    assert_eq!(summary.revision, rev);
    assert_eq!(summary.schema_version, SEALED_RECORD_VERSION);
    assert_eq!(summary.aead, "xchacha20poly1305");
    assert_eq!(summary.ciphertext_len, secret.len());
    assert_eq!(summary.body_nonce_len, NONCE_LEN);
    assert_eq!(summary.body_tag_len, TAG_LEN);
    // The first put makes generation 1, so the AAD is the v2 one (F2).
    assert_eq!(summary.body_aad_len, record_aad_v2("ns", "k", 1).len());
    assert_eq!(summary.wrapped_dek_len, KEY_LEN);
    assert_eq!(summary.wrap_nonce_len, NONCE_LEN);
    assert_eq!(summary.wrap_tag_len, TAG_LEN);
    assert_eq!(summary.kek_id, active_id(&store));

    let record = backend.get("ns", "k").unwrap().unwrap();
    let debug = format!("{summary:?}");
    assert!(!debug.contains("super-secret-value"));
    assert!(!debug.contains(&hex_encode(&record.body)));
}

#[test]
fn summarize_requires_unseal_and_handles_missing_records() {
    let (store, _) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.seal();
    assert!(matches!(
        store.summarize("ns", "missing"),
        Err(SealedStoreError::Sealed)
    ));

    store.unseal(b"pw").unwrap();
    assert!(store.summarize("ns", "missing").unwrap().is_none());
}

#[test]
fn sealed_record_metadata_rejects_unknown_envelope_format() {
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "k", b"value", None).unwrap();

    let record = backend.get("ns", "k").unwrap().unwrap();
    let mut obj = match record.metadata.clone() {
        JsonValue::Object(o) => o,
        _ => panic!("bad metadata"),
    };
    for (k, v) in obj.iter_mut() {
        if k == "aead" {
            *v = JsonValue::String("unknown-aead".to_string());
        }
    }
    let tampered = JsonValue::Object(obj);
    let put = StoragePutInput::new(
        "ns".to_string(),
        "k".to_string(),
        SEALED_CONTENT_TYPE.to_string(),
        tampered,
        record.body,
    )
    .unwrap()
    .with_if_revision(Some(record.revision));
    backend.put(put).unwrap();

    assert!(matches!(
        store.summarize("ns", "k"),
        Err(SealedStoreError::Validation { .. })
    ));
}

#[test]
fn new_store_instance_can_unseal_same_backend() {
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "k", b"hello", None).unwrap();
    drop(store);
    let store2 = SealedStore::new(Arc::clone(&backend));
    assert!(store2.is_sealed());
    store2.unseal(b"pw").unwrap();
    assert_eq!(
        &*store2.get("ns", "k").unwrap().unwrap().plaintext,
        b"hello"
    );
}

#[test]
fn hex_roundtrip() {
    assert_eq!(hex_encode(&[0x00, 0xff, 0xde, 0xad]), "00ffdead");
    assert_eq!(
        hex_decode("00ffDEAD").unwrap(),
        vec![0x00, 0xff, 0xde, 0xad]
    );
    assert!(hex_decode("abc").is_err());
    assert!(hex_decode("xz").is_err());
}

#[test]
fn public_defaults_and_error_display_paths_are_covered() {
    let defaults = InitOptions::default();
    assert_eq!(defaults.argon2id_time_cost, DEFAULT_ARGON2_TIME_COST);
    assert_eq!(defaults.argon2id_memory_kib, DEFAULT_ARGON2_MEMORY_KIB);
    assert_eq!(defaults.argon2id_parallelism, DEFAULT_ARGON2_PARALLELISM);
    assert!(defaults.salt_override.is_none());

    let errors = [
        SealedStoreError::AlreadyInitialized,
        SealedStoreError::NotInitialized,
        SealedStoreError::Sealed,
        SealedStoreError::BadPassword,
        SealedStoreError::InvalidKek,
        SealedStoreError::Tamper {
            namespace: "ns".into(),
            key: "key".into(),
        },
        SealedStoreError::Storage(StorageError::Backend {
            message: "backend unavailable".into(),
        }),
        SealedStoreError::Crypto("primitive rejected input".into()),
        SealedStoreError::Validation {
            field: "field".into(),
            message: "invalid".into(),
        },
    ];
    for error in errors {
        assert!(error.to_string().starts_with("vault-sealed-store"));
    }
}

#[test]
fn manifest_parser_rejects_each_bounded_field_shape() {
    let mut missing_keks = valid_manifest_metadata();
    let JsonValue::Object(fields) = &mut missing_keks else {
        unreachable!();
    };
    fields.retain(|(name, _)| name != "keks");
    assert_validation_field(Manifest::parse(&missing_keks).unwrap_err(), "keks");

    let mut non_array_keks = valid_manifest_metadata();
    set_object_field(
        &mut non_array_keks,
        "keks",
        JsonValue::String("not-an-array".into()),
    );
    assert_validation_field(Manifest::parse(&non_array_keks).unwrap_err(), "keks");

    let mut empty_keks = valid_manifest_metadata();
    set_object_field(&mut empty_keks, "keks", JsonValue::Array(Vec::new()));
    assert_validation_field(Manifest::parse(&empty_keks).unwrap_err(), "keks");

    let mut unsupported_status = valid_manifest_metadata();
    set_first_kek_field(
        &mut unsupported_status,
        "status",
        JsonValue::String("unknown".into()),
    );
    assert_validation_field(Manifest::parse(&unsupported_status).unwrap_err(), "status");

    let mut invalid_salt_hex = valid_manifest_metadata();
    set_first_kek_field(
        &mut invalid_salt_hex,
        "salt",
        JsonValue::String("zz".into()),
    );
    assert_validation_field(Manifest::parse(&invalid_salt_hex).unwrap_err(), "salt");

    let mut short_salt = valid_manifest_metadata();
    set_first_kek_field(
        &mut short_salt,
        "salt",
        JsonValue::String(hex_encode(&[0; 7])),
    );
    assert_validation_field(Manifest::parse(&short_salt).unwrap_err(), "salt");

    let mut invalid_verifier_hex = valid_manifest_metadata();
    set_first_kek_field(
        &mut invalid_verifier_hex,
        "verifier_ct",
        JsonValue::String("zz".into()),
    );
    assert_validation_field(
        Manifest::parse(&invalid_verifier_hex).unwrap_err(),
        "verifier_ct",
    );

    let mut short_verifier = valid_manifest_metadata();
    set_first_kek_field(
        &mut short_verifier,
        "verifier_ct",
        JsonValue::String(hex_encode(&[0; 1])),
    );
    assert_validation_field(Manifest::parse(&short_verifier).unwrap_err(), "verifier_ct");
}

#[test]
fn sealed_metadata_and_json_helpers_reject_malformed_values() {
    let valid = || {
        build_sealed_metadata(&SealedRecordMeta {
            version: 0,
            aead: String::new(),
            body_nonce: [0; NONCE_LEN],
            body_tag: [0; TAG_LEN],
            body_aad: b"aad".to_vec(),
            wrapped_dek: vec![0; KEY_LEN],
            wrap_nonce: [0; NONCE_LEN],
            wrap_tag: [0; TAG_LEN],
            kek_id: "kek-1".to_string(),
            generation: None,
        })
    };
    let parse_error = |metadata: &JsonValue| match SealedRecordMeta::parse(metadata) {
        Ok(_) => panic!("expected malformed metadata to fail"),
        Err(error) => error,
    };

    let mut bad_version = valid();
    set_object_field(
        &mut bad_version,
        "vault_sealed_version",
        JsonValue::Number(JsonNumber::Integer(999)),
    );
    assert_validation_field(parse_error(&bad_version), "vault_sealed_version");

    let mut invalid_aad = valid();
    set_object_field(&mut invalid_aad, "body_aad", JsonValue::String("zz".into()));
    assert_validation_field(parse_error(&invalid_aad), "body_aad");

    let mut invalid_wrapped_dek = valid();
    set_object_field(
        &mut invalid_wrapped_dek,
        "wrapped_dek",
        JsonValue::String("zz".into()),
    );
    assert_validation_field(parse_error(&invalid_wrapped_dek), "wrapped_dek");

    assert_validation_field(
        expect_object(&JsonValue::Null, "object").unwrap_err(),
        "object",
    );
    assert_validation_field(get_field(&[], "missing").unwrap_err(), "missing");
    let number_field = [(
        "value".to_string(),
        JsonValue::Number(JsonNumber::Integer(1)),
    )];
    assert_validation_field(get_string(&number_field, "value").unwrap_err(), "value");
    let negative_field = [(
        "value".to_string(),
        JsonValue::Number(JsonNumber::Integer(-1)),
    )];
    assert_validation_field(get_u32(&negative_field, "value").unwrap_err(), "value");
    assert_validation_field(get_u64(&negative_field, "value").unwrap_err(), "value");
    assert_validation_field(hex_decode_fixed::<2>("zz", "hex").unwrap_err(), "hex");
    assert_validation_field(hex_decode_fixed::<2>("00", "hex").unwrap_err(), "hex");
}

#[test]
fn kek_id_increments_and_rejects_overflow() {
    let e = [
        KekEntry {
            id: "kek-1".into(),
            status: "retired",
            source: KekSource::PasswordDerived,
            salt: Some(vec![0; 16]),
            verifier_nonce: [0; NONCE_LEN],
            verifier_tag: [0; TAG_LEN],
            verifier_ct: vec![],
        },
        KekEntry {
            id: "kek-7".into(),
            status: "active",
            source: KekSource::PasswordDerived,
            salt: Some(vec![0; 16]),
            verifier_nonce: [0; NONCE_LEN],
            verifier_tag: [0; TAG_LEN],
            verifier_ct: vec![],
        },
    ];
    assert_eq!(next_kek_id(&e, None).unwrap(), "kek-8");
    assert_eq!(next_kek_id(&[], None).unwrap(), "kek-1");
    // F12: the vault id rides along, and both formats count.
    let vault = [0xab; VAULT_ID_BYTES];
    assert_eq!(
        next_kek_id(&e, Some(&vault)).unwrap(),
        format!("kek-8.{}", "ab".repeat(VAULT_ID_BYTES))
    );

    // Overflow case.
    let overflow = [KekEntry {
        id: format!("kek-{}", u64::MAX),
        status: "active",
        source: KekSource::PasswordDerived,
        salt: Some(vec![0; 16]),
        verifier_nonce: [0; NONCE_LEN],
        verifier_tag: [0; TAG_LEN],
        verifier_ct: vec![],
    }];
    assert!(matches!(
        next_kek_id(&overflow, None),
        Err(SealedStoreError::Validation { .. })
    ));
}

#[test]
fn init_validates_short_salt_override() {
    let (store, _) = new_store();
    let mut opts = fast_opts();
    opts.salt_override = Some(vec![1, 2, 3]); // too short
    let err = store.init(b"pw", &opts).unwrap_err();
    assert!(matches!(err, SealedStoreError::Validation { .. }));
}

#[test]
fn init_validates_bogus_argon2_params() {
    let (store, _) = new_store();
    let mut opts = fast_opts();
    opts.argon2id_time_cost = 999; // way above the max
    let err = store.init(b"pw", &opts).unwrap_err();
    assert!(matches!(err, SealedStoreError::Validation { .. }));

    let (store, _) = new_store();
    let mut opts = fast_opts();
    opts.argon2id_parallelism = 0;
    let err = store.init(b"pw", &opts).unwrap_err();
    assert!(matches!(err, SealedStoreError::Validation { .. }));

    let (store, _) = new_store();
    let mut opts = fast_opts();
    // memory must be >= 8 * parallelism
    opts.argon2id_parallelism = 4;
    opts.argon2id_memory_kib = 8;
    let err = store.init(b"pw", &opts).unwrap_err();
    assert!(matches!(err, SealedStoreError::Validation { .. }));
}

#[test]
fn tampered_manifest_with_huge_memory_is_rejected() {
    // Attacker rewrites the manifest to demand 4 GiB of RAM at unseal
    // time. parse() must reject it before we call Argon2.
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    let mf = backend
        .get(RESERVED_NAMESPACE, MANIFEST_KEY)
        .unwrap()
        .unwrap();
    let mut obj = match mf.metadata.clone() {
        JsonValue::Object(o) => o,
        _ => panic!("bad manifest"),
    };
    for (k, v) in obj.iter_mut() {
        if k == "kdf_memory_cost_kib" {
            *v = JsonValue::Number(JsonNumber::Integer(8 * 1024 * 1024)); // 8 GiB
        }
    }
    let tampered = JsonValue::Object(obj);
    let put = StoragePutInput::new(
        RESERVED_NAMESPACE.to_string(),
        MANIFEST_KEY.to_string(),
        MANIFEST_CONTENT_TYPE.to_string(),
        tampered,
        Vec::new(),
    )
    .unwrap()
    .with_if_revision(Some(mf.revision));
    backend.put(put).unwrap();

    let store2 = SealedStore::new(Arc::clone(&backend));
    let err = store2.unseal(b"pw").unwrap_err();
    assert!(matches!(err, SealedStoreError::Validation { .. }));
}

#[test]
fn rotate_kek_rewraps_records_across_namespaces() {
    let (store, _) = new_store();
    store.init(b"old-pw", &fast_opts()).unwrap();
    store.put("ns1", "a", b"A", None).unwrap();
    store.put("ns2", "b", b"B", None).unwrap();

    let vault = vault_of(&active_id(&store));
    let report = store.rotate_kek(b"old-pw", b"new-pw").unwrap();
    assert_eq!(report.records_rewrapped, 2);
    // F12: rotation moves to KEK 2 and keeps the vault id.
    assert_eq!(parse_kek_id(&report.new_kek_id), Some((2, Some(vault))));

    // Reads under new KEK (just unsealed in-place by rotate) must succeed.
    assert_eq!(&*store.get("ns1", "a").unwrap().unwrap().plaintext, b"A");
    assert_eq!(&*store.get("ns2", "b").unwrap().unwrap().plaintext, b"B");

    // Sealing + unseal with new password.
    store.seal();
    store.unseal(b"new-pw").unwrap();
    assert_eq!(&*store.get("ns1", "a").unwrap().unwrap().plaintext, b"A");

    // Old password must also still unseal (retired entry remains), and
    // under that unseal, get() returns Tamper because records now have
    // kek-2 but unsealed is kek-1.
    store.seal();
    store.unseal(b"old-pw").unwrap();
    match store.get("ns1", "a") {
        Err(SealedStoreError::Tamper { .. }) => {}
        other => panic!("expected Tamper, got {:?}", other.map(|_| "Ok(..)").err()),
    }
}

#[test]
fn namespace_registry_filters_reserved() {
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("real", "k", b"v", None).unwrap();

    // Check what ended up in the side record.
    let rec = backend
        .get(RESERVED_NAMESPACE, NAMESPACES_KEY)
        .unwrap()
        .unwrap();
    let names = parse_namespaces(&rec.metadata);
    assert_eq!(names, vec!["real".to_string()]);

    // Even if an attacker injects the reserved namespace into the list,
    // list_registered_namespaces must filter it out.
    let tampered = build_namespaces_json(&["real".to_string(), RESERVED_NAMESPACE.to_string()]);
    let put = StoragePutInput::new(
        RESERVED_NAMESPACE.to_string(),
        NAMESPACES_KEY.to_string(),
        NAMESPACES_CONTENT_TYPE.to_string(),
        tampered,
        Vec::new(),
    )
    .unwrap()
    .with_if_revision(Some(rec.revision));
    backend.put(put).unwrap();

    let names = store.list_registered_namespaces().unwrap();
    assert_eq!(names, vec!["real".to_string()]);
}

#[test]
fn put_on_sealed_store_does_not_write_registry() {
    // Regression guard: an unauthenticated caller holding a handle on a
    // sealed store must not be able to mutate the namespace registry by
    // spamming puts that each return Sealed.
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.seal();
    let err = store.put("evilns", "k", b"v", None).unwrap_err();
    assert!(matches!(err, SealedStoreError::Sealed));
    // Registry must not exist (init never created one).
    assert!(backend
        .get(RESERVED_NAMESPACE, NAMESPACES_KEY)
        .unwrap()
        .is_none());
}

#[test]
fn manifest_with_duplicate_kek_ids_is_rejected() {
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    let mf = backend
        .get(RESERVED_NAMESPACE, MANIFEST_KEY)
        .unwrap()
        .unwrap();
    let mut obj = match mf.metadata.clone() {
        JsonValue::Object(o) => o,
        _ => panic!("bad manifest"),
    };
    for (k, v) in obj.iter_mut() {
        if k == "keks" {
            if let JsonValue::Array(arr) = v {
                if let Some(first) = arr.first().cloned() {
                    arr.push(first); // inject duplicate
                }
            }
        }
    }
    let tampered = JsonValue::Object(obj);
    let put = StoragePutInput::new(
        RESERVED_NAMESPACE.to_string(),
        MANIFEST_KEY.to_string(),
        MANIFEST_CONTENT_TYPE.to_string(),
        tampered,
        Vec::new(),
    )
    .unwrap()
    .with_if_revision(Some(mf.revision));
    backend.put(put).unwrap();

    let store2 = SealedStore::new(Arc::clone(&backend));
    let err = store2.unseal(b"pw").unwrap_err();
    assert!(matches!(err, SealedStoreError::Validation { .. }));
}

#[test]
fn manifest_with_unknown_kek_source_is_rejected() {
    let (store, backend) = new_store();
    store.init_with_kek(&[0xA5; KEY_LEN]).unwrap();
    let manifest = backend
        .get(RESERVED_NAMESPACE, MANIFEST_KEY)
        .unwrap()
        .unwrap();
    let mut metadata = match manifest.metadata.clone() {
        JsonValue::Object(fields) => fields,
        _ => panic!("bad manifest"),
    };
    for (_, value) in metadata.iter_mut().filter(|(key, _)| key == "keks") {
        if let JsonValue::Array(entries) = value {
            if let Some(JsonValue::Object(fields)) = entries.first_mut() {
                for (_, value) in fields.iter_mut().filter(|(key, _)| key == "source") {
                    *value = JsonValue::String("attacker-controlled".to_string());
                }
            }
        }
    }
    let update = StoragePutInput::new(
        RESERVED_NAMESPACE.to_string(),
        MANIFEST_KEY.to_string(),
        MANIFEST_CONTENT_TYPE.to_string(),
        JsonValue::Object(metadata),
        Vec::new(),
    )
    .unwrap()
    .with_if_revision(Some(manifest.revision));
    backend.put(update).unwrap();

    let reopened = SealedStore::new(Arc::clone(&backend));
    assert!(matches!(
        reopened.unseal_with_kek(&[0xA5; KEY_LEN]),
        Err(SealedStoreError::Validation { ref field, .. }) if field == "source"
    ));
}

// ---- freshness (VLT01 F1-F10) ------------------------------------------
//
// Each attack below is performed exactly the way someone with write
// access to the storage directory, and no KEK, would perform it: by
// copying record files aside and putting them back.

/// A record file, exactly as stored, to put back later.
fn snapshot(backend: &Arc<dyn StorageBackend>, namespace: &str, key: &str) -> StoragePutInput {
    let record = backend.get(namespace, key).unwrap().unwrap();
    StoragePutInput::new(
        record.namespace,
        record.key,
        record.content_type,
        record.metadata,
        record.body,
    )
    .unwrap()
}

fn restore(backend: &Arc<dyn StorageBackend>, file: StoragePutInput) {
    backend.put(file).unwrap();
}

fn assert_tamper(result: Result<Option<SealedRecord>, SealedStoreError>) {
    assert!(
        matches!(result, Err(SealedStoreError::Tamper { .. })),
        "expected Tamper, got {:?}",
        result.map(|record| record.map(|record| record.plaintext.to_vec()))
    );
}

fn read(store: &SealedStore, namespace: &str, key: &str) -> Vec<u8> {
    store
        .get(namespace, key)
        .unwrap()
        .unwrap()
        .plaintext
        .to_vec()
}

/// Write a format-1 record the way the previous release did: no
/// generation, the v1 AAD, and no index.
fn put_v1(store: &SealedStore, backend: &Arc<dyn StorageBackend>, key: &str, plaintext: &[u8]) {
    let guard = store.state.lock().unwrap();
    let unsealed = guard.unsealed.as_ref().unwrap();
    let (metadata, body, _) =
        seal_envelope(unsealed, "ns", key, &record_aad("ns", key), None, plaintext).unwrap();
    backend
        .put(
            StoragePutInput::new(
                "ns".to_string(),
                key.to_string(),
                SEALED_CONTENT_TYPE.to_string(),
                metadata,
                body,
            )
            .unwrap(),
        )
        .unwrap();
}

fn index_of(store: &SealedStore, namespace: &str) -> Option<FreshnessIndex> {
    let guard = store.state.lock().unwrap();
    let unsealed = guard.unsealed.as_ref().unwrap();
    store
        .load_index(unsealed, namespace)
        .unwrap()
        .map(|(index, _)| index)
}

#[test]
fn rolling_back_one_record_file_is_tamper() {
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "k", b"leaked", None).unwrap();
    let old = snapshot(&backend, "ns", "k");
    store.put("ns", "k", b"rotated", None).unwrap();
    assert_eq!(read(&store, "ns", "k"), b"rotated");

    restore(&backend, old);
    assert_tamper(store.get("ns", "k"));
}

#[test]
fn resurrecting_a_deleted_record_is_tamper() {
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "k", b"revoked", None).unwrap();
    let old = snapshot(&backend, "ns", "k");
    store.delete("ns", "k", None).unwrap();
    assert!(store.get("ns", "k").unwrap().is_none());

    restore(&backend, old);
    assert_tamper(store.get("ns", "k"));

    // A put after the delete continues past the tombstone and is read.
    store.put("ns", "k", b"reissued", None).unwrap();
    assert_eq!(read(&store, "ns", "k"), b"reissued");
    let entry = index_of(&store, "ns").unwrap().entries["k"];
    // Generation 1, tombstone 2 (one past, F5), then the put at 3.
    assert_eq!((entry.generation, entry.state), (3, EntryState::Live));
}

#[test]
fn a_record_ahead_of_its_index_is_accepted() {
    // A crash between the record write and the index write (F4).
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "k", b"one", None).unwrap();
    let index_then = snapshot(&backend, RESERVED_NAMESPACE, &freshness_key("ns"));
    store.put("ns", "k", b"two", None).unwrap();

    restore(&backend, index_then);
    // A restarted process has no epoch floor, sees the stale index, and
    // still reads the newer record.
    let restarted = SealedStore::new(Arc::clone(&backend));
    restarted.unseal(b"pw").unwrap();
    assert_eq!(read(&restarted, "ns", "k"), b"two");
    // The next put absorbs it first, then moves past it (F4).
    restarted.put("ns", "k", b"three", None).unwrap();
    assert_eq!(read(&restarted, "ns", "k"), b"three");
    assert_eq!(
        index_of(&restarted, "ns").unwrap().entries["k"].generation,
        3
    );
}

fn reopen(backend: &Arc<dyn StorageBackend>) -> SealedStore {
    let store = SealedStore::new(Arc::clone(backend));
    store.unseal(b"pw").unwrap();
    store
}

#[test]
fn a_put_after_a_lost_index_update_never_reuses_a_generation() {
    // Review finding HIGH-1(b). "two" is written but its index update
    // is lost; "three" must not be written at the same generation, or
    // putting the saved "two" back would pass.
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "k", b"one", None).unwrap();
    let index_then = snapshot(&backend, RESERVED_NAMESPACE, &freshness_key("ns"));
    store.put("ns", "k", b"two", None).unwrap();
    restore(&backend, index_then); // the lost index update
    let two = snapshot(&backend, "ns", "k");

    let restarted = reopen(&backend);
    restarted.put("ns", "k", b"three", None).unwrap();
    restore(&backend, two);
    assert_tamper(reopen(&backend).get("ns", "k"));
}

#[test]
fn a_reused_generation_is_told_apart_by_its_tag() {
    // Review finding HIGH-1(a), with the newer record deleted first, so
    // there is nothing on disk for the next put to absorb: the put does
    // reuse generation 2, and only the pinned tag tells the files apart.
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "k", b"one", None).unwrap();
    let index_then = snapshot(&backend, RESERVED_NAMESPACE, &freshness_key("ns"));
    store.put("ns", "k", b"two", None).unwrap();
    let two = snapshot(&backend, "ns", "k");
    restore(&backend, index_then);
    backend.delete("ns", "k", None).unwrap();

    let restarted = reopen(&backend);
    restarted.put("ns", "k", b"three", None).unwrap();
    assert_eq!(
        index_of(&restarted, "ns").unwrap().entries["k"].generation,
        2
    );
    restore(&backend, two);
    assert_tamper(reopen(&backend).get("ns", "k"));
}

#[test]
fn an_old_index_put_back_is_not_laundered_by_a_later_write() {
    // Review finding MEDIUM-2: restore the index, let the owner write
    // something else, then restore the target's old record.
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "j", b"j-leaked", None).unwrap();
    let index_then = snapshot(&backend, RESERVED_NAMESPACE, &freshness_key("ns"));
    let leaked = snapshot(&backend, "ns", "j");
    store.put("ns", "j", b"j-rotated", None).unwrap();

    // In the same process the epoch floor refuses the old index outright.
    restore(&backend, index_then);
    assert!(matches!(
        store.put("ns", "other", b"x", None),
        Err(SealedStoreError::Tamper { .. })
    ));

    // After a restart there is no floor. The write absorbs j's newer
    // record before building on the stale index, so the floor it seals
    // is j's real one.
    let restarted = reopen(&backend);
    restarted.put("ns", "other", b"x", None).unwrap();
    restore(&backend, leaked);
    assert_tamper(reopen(&backend).get("ns", "j"));
}

#[test]
fn a_forged_generation_cannot_set_a_tombstone() {
    // Review finding L1: delete must not take its tombstone from
    // plaintext metadata.
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "k", b"v", None).unwrap();
    let record = backend.get("ns", "k").unwrap().unwrap();
    let mut metadata = record.metadata.clone();
    set_object_field(
        &mut metadata,
        "generation",
        JsonValue::Number(JsonNumber::Integer(i64::MAX)),
    );
    backend
        .put(
            StoragePutInput::new(
                record.namespace,
                record.key,
                record.content_type,
                metadata,
                record.body,
            )
            .unwrap(),
        )
        .unwrap();
    store.delete("ns", "k", None).unwrap();
    // One past the authentic generation 1, not the forged one.
    assert_eq!(index_of(&store, "ns").unwrap().entries["k"].generation, 2);
    store.put("ns", "k", b"after", None).unwrap();
    assert_eq!(read(&store, "ns", "k"), b"after");
}

#[test]
fn one_unopenable_v1_file_does_not_block_writes() {
    // Review finding L4.
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    put_v1(&store, &backend, "good", b"fine");
    put_v1(&store, &backend, "bad", b"soon corrupt");
    let bad = backend.get("ns", "bad").unwrap().unwrap();
    let mut body = bad.body.clone();
    body[0] ^= 1;
    backend
        .put(
            StoragePutInput::new(bad.namespace, bad.key, bad.content_type, bad.metadata, body)
                .unwrap(),
        )
        .unwrap();

    store.put("ns", "new", b"x", None).unwrap();
    assert_eq!(read(&store, "ns", "good"), b"fine");
    assert_tamper(store.get("ns", "bad"));
    store.delete("ns", "bad", None).unwrap();
    store.put("ns", "bad", b"replaced", None).unwrap();
    assert_eq!(read(&store, "ns", "bad"), b"replaced");
}

#[test]
fn deleting_the_index_of_a_migrated_namespace_is_tamper() {
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "k", b"value", None).unwrap();
    backend
        .delete(RESERVED_NAMESPACE, &freshness_key("ns"), None)
        .unwrap();

    // A fresh store instance, so nothing is cached.
    let reopened = SealedStore::new(Arc::clone(&backend));
    reopened.unseal(b"pw").unwrap();
    assert_tamper(reopened.get("ns", "k"));
    // And a write refuses to adopt what it finds (F6 step 1).
    assert!(matches!(
        reopened.put("ns", "other", b"x", None),
        Err(SealedStoreError::Tamper { .. })
    ));
}

#[test]
fn a_tampered_index_is_tamper_not_absent() {
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "k", b"value", None).unwrap();
    let record = backend
        .get(RESERVED_NAMESPACE, &freshness_key("ns"))
        .unwrap()
        .unwrap();
    let mut body = record.body.clone();
    body[0] ^= 1;
    backend
        .put(
            StoragePutInput::new(
                record.namespace,
                record.key,
                record.content_type,
                record.metadata,
                body,
            )
            .unwrap(),
        )
        .unwrap();
    let reopened = SealedStore::new(Arc::clone(&backend));
    reopened.unseal(b"pw").unwrap();
    assert_tamper(reopened.get("ns", "k"));
}

#[test]
fn format_one_records_read_until_migrated_and_never_after() {
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    put_v1(&store, &backend, "old", b"from the last release");
    let original_v1 = snapshot(&backend, "ns", "old");

    // No index yet: the v1 record reads as before.
    assert!(index_of(&store, "ns").is_none());
    assert_eq!(read(&store, "ns", "old"), b"from the last release");

    // The first write migrates the namespace (F6).
    store.put("ns", "new", b"fresh", None).unwrap();
    let index = index_of(&store, "ns").unwrap();
    assert!(!index.has_legacy());
    assert_eq!(index.entries["old"].generation, 1);
    let migrated = backend.get("ns", "old").unwrap().unwrap();
    assert_eq!(
        SealedRecordMeta::parse(&migrated.metadata)
            .unwrap()
            .generation,
        Some(1)
    );
    assert_eq!(read(&store, "ns", "old"), b"from the last release");
    assert_eq!(read(&store, "ns", "new"), b"fresh");

    // Putting the pre-migration v1 file back is now a rollback.
    restore(&backend, original_v1);
    assert_tamper(store.get("ns", "old"));
}

#[test]
fn a_crash_mid_migration_is_resumed_by_the_next_write() {
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    put_v1(&store, &backend, "a", b"alpha");
    put_v1(&store, &backend, "b", b"beta");
    // Steps 1-2 only, then "crash".
    {
        let guard = store.state.lock().unwrap();
        store
            .begin_migration(guard.unsealed.as_ref().unwrap(), "ns")
            .unwrap();
    }
    assert!(index_of(&store, "ns").unwrap().has_legacy());
    // Legacy entries still read their v1 records.
    assert_eq!(read(&store, "ns", "a"), b"alpha");

    store.put("ns", "c", b"gamma", None).unwrap();
    let index = index_of(&store, "ns").unwrap();
    assert!(!index.has_legacy());
    for key in ["a", "b", "c"] {
        assert_eq!(index.entries[key].state, EntryState::Live, "{key}");
    }
    assert_eq!(read(&store, "ns", "b"), b"beta");
}

#[test]
fn a_delete_that_fails_its_revision_check_leaves_the_record_readable() {
    let (store, _backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    let first = store.put("ns", "k", b"one", None).unwrap();
    store.put("ns", "k", b"two", None).unwrap();
    assert!(matches!(
        store.delete("ns", "k", Some(first)),
        Err(SealedStoreError::Storage(StorageError::Conflict { .. }))
    ));
    assert_eq!(read(&store, "ns", "k"), b"two");
}

#[test]
fn deleting_an_unknown_key_still_tombstones_it() {
    let (store, _backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "k", b"v", None).unwrap();
    store.delete("ns", "never-seen", None).unwrap();
    let entry = index_of(&store, "ns").unwrap().entries["never-seen"];
    assert_eq!((entry.generation, entry.state), (1, EntryState::Tombstone));
}

/// A put whose record landed but whose index update did not: put
/// `value`, then put the index back as it was before.
fn put_with_lost_index_update(
    store: &SealedStore,
    backend: &Arc<dyn StorageBackend>,
    key: &str,
    value: &[u8],
) {
    let index_before = snapshot(backend, RESERVED_NAMESPACE, &freshness_key("ns"));
    store.put("ns", key, value, None).unwrap();
    restore(backend, index_before);
}

#[test]
fn a_delete_cannot_be_undone_by_hiding_an_uncommitted_record() {
    // Re-review finding: the uncommitted record is at n + 1, it is hidden
    // while the delete runs, then put back. Tombstoning at n would let it
    // through; F5 tombstones at n + 1.
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "k", b"one", None).unwrap();
    put_with_lost_index_update(&store, &backend, "k", b"uncommitted");
    let restarted = reopen(&backend); // no epoch floor across a restart
    let hidden = snapshot(&backend, "ns", "k");
    backend.delete("ns", "k", None).unwrap();
    restarted.delete("ns", "k", None).unwrap();
    restore(&backend, hidden);
    assert_tamper(restarted.get("ns", "k"));
    restarted.put("ns", "other", b"x", None).unwrap();
    assert_tamper(reopen(&backend).get("ns", "k"));
}

#[test]
fn a_delete_of_a_new_key_cannot_be_undone_by_hiding_its_record() {
    // The same, for a key the index has never seen.
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "anchor", b"a", None).unwrap();
    put_with_lost_index_update(&store, &backend, "fresh", b"uncommitted");
    let restarted = reopen(&backend);
    let hidden = snapshot(&backend, "ns", "fresh");
    backend.delete("ns", "fresh", None).unwrap();
    restarted.delete("ns", "fresh", None).unwrap();
    restore(&backend, hidden);
    assert_tamper(restarted.get("ns", "fresh"));
}

#[test]
fn a_planted_unknown_kek_id_does_not_block_migration() {
    // Third-review LOW-1: only a KEK the manifest lists as retired stops
    // migration.
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    put_v1(&store, &backend, "planted", b"junk");
    let planted = backend.get("ns", "planted").unwrap().unwrap();
    let mut metadata = planted.metadata.clone();
    set_object_field(&mut metadata, "kek_id", JsonValue::String("kek-999".into()));
    backend
        .put(
            StoragePutInput::new(
                planted.namespace,
                planted.key,
                planted.content_type,
                metadata,
                planted.body,
            )
            .unwrap(),
        )
        .unwrap();
    store.put("ns", "real", b"ok", None).unwrap();
    assert_eq!(read(&store, "ns", "real"), b"ok");
    assert_tamper(store.get("ns", "planted"));
}

#[test]
fn migration_waits_for_an_interrupted_rotation() {
    // Re-review LOW-b: a v1 record under a retired KEK is recoverable by
    // resuming rotation, so migration must not strand it.
    let (store, backend) = new_store();
    store.init(b"old", &fast_opts()).unwrap();
    // Written straight to the backend, so the namespace is unregistered
    // and the rotation below leaves this record under the old KEK.
    put_v1(&store, &backend, "stranded", b"keep me");
    store.rotate_kek(b"old", b"new").unwrap();
    assert!(matches!(
        store.put("ns", "new", b"x", None),
        Err(SealedStoreError::Validation { ref field, .. }) if field == "kek_id"
    ));
    assert!(index_of(&store, "ns").unwrap().has_legacy());
}

#[test]
fn rotation_rewraps_the_freshness_index() {
    let (store, backend) = new_store();
    store.init(b"old", &fast_opts()).unwrap();
    store.put("ns", "k", b"value", None).unwrap();
    let report = store.rotate_kek(b"old", b"new").unwrap();

    let index = backend
        .get(RESERVED_NAMESPACE, &freshness_key("ns"))
        .unwrap()
        .unwrap();
    assert_eq!(
        SealedRecordMeta::parse(&index.metadata).unwrap().kek_id,
        report.new_kek_id
    );
    let reopened = SealedStore::new(Arc::clone(&backend));
    reopened.unseal(b"new").unwrap();
    assert_eq!(read(&reopened, "ns", "k"), b"value");
    reopened.put("ns", "k", b"after", None).unwrap();
    assert_eq!(read(&reopened, "ns", "k"), b"after");
}

#[test]
fn record_metadata_binds_version_to_generation() {
    let base = || {
        build_sealed_metadata(&SealedRecordMeta {
            version: 0,
            aead: String::new(),
            body_nonce: [0; NONCE_LEN],
            body_tag: [0; TAG_LEN],
            body_aad: b"aad".to_vec(),
            wrapped_dek: vec![0; KEY_LEN],
            wrap_nonce: [0; NONCE_LEN],
            wrap_tag: [0; TAG_LEN],
            kek_id: "kek-1".to_string(),
            generation: Some(3),
        })
    };
    assert_eq!(
        SealedRecordMeta::parse(&base()).unwrap().generation,
        Some(3)
    );

    let mut zero = base();
    set_object_field(
        &mut zero,
        "generation",
        JsonValue::Number(JsonNumber::Integer(0)),
    );
    assert_validation_field(SealedRecordMeta::parse(&zero).err().unwrap(), "generation");

    let mut v1_with_generation = base();
    set_object_field(
        &mut v1_with_generation,
        "vault_sealed_version",
        JsonValue::Number(JsonNumber::Integer(1)),
    );
    assert_validation_field(
        SealedRecordMeta::parse(&v1_with_generation).err().unwrap(),
        "generation",
    );

    let JsonValue::Object(mut fields) = base() else {
        unreachable!()
    };
    fields.retain(|(name, _)| name != "generation");
    assert_validation_field(
        SealedRecordMeta::parse(&JsonValue::Object(fields))
            .err()
            .unwrap(),
        "generation",
    );
}

#[test]
fn editing_the_generation_in_plaintext_metadata_is_caught_by_the_aad() {
    let (store, backend) = new_store();
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "k", b"one", None).unwrap();
    let old = backend.get("ns", "k").unwrap().unwrap();
    store.put("ns", "k", b"two", None).unwrap();
    // Bump the stale file's generation to look current.
    let mut metadata = old.metadata.clone();
    set_object_field(
        &mut metadata,
        "generation",
        JsonValue::Number(JsonNumber::Integer(2)),
    );
    backend
        .put(
            StoragePutInput::new(old.namespace, old.key, old.content_type, metadata, old.body)
                .unwrap(),
        )
        .unwrap();
    assert_tamper(store.get("ns", "k"));
}

// ---- the freshness anchor (VLT01 F11) ----------------------------------

/// An anchor in memory, shared across "restarts" of the store.
#[derive(Default)]
struct MemoryAnchor(
    Mutex<HashMap<String, u64>>,
    Mutex<Option<[u8; VAULT_ID_BYTES]>>,
);

impl FreshnessAnchor for MemoryAnchor {
    fn load(&self, namespace: &str) -> Result<Option<u64>, AnchorError> {
        Ok(self.0.lock().unwrap().get(namespace).copied())
    }
    fn advance(&self, namespace: &str, epoch: u64) -> Result<(), AnchorError> {
        let mut map = self.0.lock().unwrap();
        let entry = map.entry(namespace.to_string()).or_insert(epoch);
        *entry = (*entry).max(epoch);
        Ok(())
    }
    fn vault_id(&self) -> Result<Option<[u8; VAULT_ID_BYTES]>, AnchorError> {
        Ok(*self.1.lock().unwrap())
    }
    fn bind_vault(&self, id: &[u8; VAULT_ID_BYTES], reset: bool) -> Result<(), AnchorError> {
        let mut vault = self.1.lock().unwrap();
        if reset {
            self.0.lock().unwrap().clear();
        } else if vault.is_some_and(|existing| existing != *id) {
            return Err(AnchorError::Invalid);
        }
        *vault = Some(*id);
        Ok(())
    }
}

fn anchored(backend: &Arc<dyn StorageBackend>, anchor: &Arc<MemoryAnchor>) -> SealedStore {
    let store = SealedStore::with_anchor(Arc::clone(backend), anchor.clone());
    if store.status().unwrap().initialized {
        store.unseal(b"pw").unwrap();
    } else {
        store.init(b"pw", &fast_opts()).unwrap();
    }
    store
}

#[test]
fn the_anchor_refuses_a_restored_pair_across_a_restart() {
    // F10's "consistent pair", which the index alone accepts after a
    // restart.
    let backend: Arc<dyn StorageBackend> = Arc::new(InMemoryStorageBackend::new());
    backend.initialize().unwrap();
    let anchor = Arc::new(MemoryAnchor::default());
    let store = anchored(&backend, &anchor);
    store.put("ns", "k", b"leaked", None).unwrap();
    let old_index = snapshot(&backend, RESERVED_NAMESPACE, &freshness_key("ns"));
    let old_record = snapshot(&backend, "ns", "k");
    store.put("ns", "k", b"rotated", None).unwrap();
    drop(store);

    restore(&backend, old_index);
    restore(&backend, old_record);
    // Without the anchor, a restarted store accepts the pair...
    assert_eq!(
        reopen(&backend)
            .get("ns", "k")
            .unwrap()
            .unwrap()
            .plaintext
            .to_vec(),
        b"leaked"
    );
    // ...and with it, it does not.
    assert_tamper(anchored(&backend, &anchor).get("ns", "k"));
}

#[test]
fn the_anchor_refuses_a_deleted_index_and_a_restored_v1_file() {
    // F10's "no index" case.
    let backend: Arc<dyn StorageBackend> = Arc::new(InMemoryStorageBackend::new());
    backend.initialize().unwrap();
    let anchor = Arc::new(MemoryAnchor::default());
    let store = anchored(&backend, &anchor);
    put_v1(&store, &backend, "k", b"pre-migration");
    let v1 = snapshot(&backend, "ns", "k");
    store.put("ns", "other", b"x", None).unwrap(); // migrates
    store.put("ns", "k", b"current", None).unwrap();
    drop(store);

    backend
        .delete(RESERVED_NAMESPACE, &freshness_key("ns"), None)
        .unwrap();
    restore(&backend, v1);
    assert_eq!(
        reopen(&backend)
            .get("ns", "k")
            .unwrap()
            .unwrap()
            .plaintext
            .to_vec(),
        b"pre-migration"
    );
    assert_tamper(anchored(&backend, &anchor).get("ns", "k"));
    // A write refuses too, rather than migrating the restored file.
    assert!(matches!(
        anchored(&backend, &anchor).put("ns", "k", b"y", None),
        Err(SealedStoreError::Tamper { .. })
    ));
}

#[test]
fn a_damaged_anchor_fails_closed() {
    let dir = std::env::temp_dir().join(format!(
        "vault-sealed-anchor-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let backend: Arc<dyn StorageBackend> = Arc::new(InMemoryStorageBackend::new());
    backend.initialize().unwrap();
    let anchor = Arc::new(FileFreshnessAnchor::open(&dir).unwrap());
    let store = SealedStore::with_anchor(Arc::clone(&backend), anchor);
    store.init(b"pw", &fast_opts()).unwrap();
    store.put("ns", "k", b"v", None).unwrap();
    assert_eq!(read(&store, "ns", "k"), b"v");
    // The anchor file for "ns" is hex("ns") = "6e73".
    std::fs::write(dir.join("6e73"), b"not an epoch").unwrap();
    let reopened = SealedStore::with_anchor(
        Arc::clone(&backend),
        Arc::new(FileFreshnessAnchor::open(&dir).unwrap()),
    );
    reopened.unseal(b"pw").unwrap();
    assert!(matches!(
        reopened.get("ns", "k"),
        Err(SealedStoreError::Storage(StorageError::Backend { .. }))
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_first_anchored_read_protects_a_vault_written_before_anchoring() {
    // Review finding MEDIUM-1: history built without an anchor, then
    // only read under one, must still be protected after the next
    // restart.
    let backend: Arc<dyn StorageBackend> = Arc::new(InMemoryStorageBackend::new());
    backend.initialize().unwrap();
    let unanchored = SealedStore::new(Arc::clone(&backend));
    unanchored.init(b"pw", &fast_opts()).unwrap();
    unanchored.put("ns", "k", b"leaked", None).unwrap();
    let old_index = snapshot(&backend, RESERVED_NAMESPACE, &freshness_key("ns"));
    let old_record = snapshot(&backend, "ns", "k");
    unanchored.put("ns", "k", b"rotated", None).unwrap();
    drop(unanchored);

    // The upgrade: an anchored store that only ever reads.
    let anchor = Arc::new(MemoryAnchor::default());
    assert_eq!(read(&anchored(&backend, &anchor), "ns", "k"), b"rotated");

    restore(&backend, old_index);
    restore(&backend, old_record);
    assert_tamper(anchored(&backend, &anchor).get("ns", "k"));
}

// ---- vault identity (VLT01 F12) ----------------------------------------

const KEK: [u8; KEY_LEN] = [0x5a; KEY_LEN];

fn fresh_backend() -> Arc<dyn StorageBackend> {
    let backend: Arc<dyn StorageBackend> = Arc::new(InMemoryStorageBackend::new());
    backend.initialize().unwrap();
    backend
}

/// Open (initializing if needed) an injected-KEK vault, as the Chief
/// daemon does.
fn injected(
    backend: &Arc<dyn StorageBackend>,
    anchor: Option<&Arc<MemoryAnchor>>,
) -> SealedStore {
    let store = match anchor {
        Some(anchor) => SealedStore::with_anchor(Arc::clone(backend), anchor.clone()),
        None => SealedStore::new(Arc::clone(backend)),
    };
    if store.status().unwrap().initialized {
        store.unseal_with_kek(&KEK).unwrap();
    } else {
        store.init_with_kek(&KEK).unwrap();
    }
    store
}

/// The same, but written the way the release before F12 wrote it.
fn pre_f12_injected(backend: &Arc<dyn StorageBackend>) -> SealedStore {
    let mut store = SealedStore::new(Arc::clone(backend));
    store.pre_f12 = true;
    if store.status().unwrap().initialized {
        store.unseal_with_kek(&KEK).unwrap();
    } else {
        store.init_with_kek(&KEK).unwrap();
    }
    store
}

fn manifest_of(backend: &Arc<dyn StorageBackend>) -> Manifest {
    Manifest::parse(
        &backend
            .get(RESERVED_NAMESPACE, MANIFEST_KEY)
            .unwrap()
            .unwrap()
            .metadata,
    )
    .unwrap()
}

fn kek_id_of(backend: &Arc<dyn StorageBackend>, namespace: &str, key: &str) -> String {
    let record = backend.get(namespace, key).unwrap().unwrap();
    SealedRecordMeta::parse(&record.metadata).unwrap().kek_id
}

#[test]
fn a_new_vault_names_itself_in_its_kek_id() {
    let first = injected(&fresh_backend(), None);
    let second = injected(&fresh_backend(), None);
    let (number, vault) = parse_kek_id(&active_id(&first)).unwrap();
    assert_eq!(number, 1);
    // Two vaults, one key: different ids.
    assert_ne!(vault, parse_kek_id(&active_id(&second)).unwrap().1);
    assert!(vault.is_some());
}

#[test]
fn another_vault_under_the_same_kek_is_refused() {
    // A reset that keeps the KEK: the old vault's files must not open
    // in the new one.
    let old = fresh_backend();
    let before = injected(&old, None);
    before.put("ns", "k", b"old-credential", None).unwrap();
    let old_record = snapshot(&old, "ns", "k");
    let old_index = snapshot(&old, RESERVED_NAMESPACE, &freshness_key("ns"));

    let new = fresh_backend();
    let after = injected(&new, None);
    after.put("ns", "other", b"current", None).unwrap();

    // Absent from this vault's index, which F3 accepts for a record
    // this vault wrote. This one names the old vault in its wrap AAD.
    restore(&new, old_record);
    assert_tamper(after.get("ns", "k"));

    // Relabelling it with this vault's KEK id does not help: the AAD it
    // was wrapped with still names the old vault.
    let planted = new.get("ns", "k").unwrap().unwrap();
    let mut metadata = planted.metadata.clone();
    set_object_field(
        &mut metadata,
        "kek_id",
        JsonValue::String(active_id(&after)),
    );
    restore(
        &new,
        StoragePutInput::new(
            "ns".to_string(),
            "k".to_string(),
            SEALED_CONTENT_TYPE.to_string(),
            metadata,
            planted.body,
        )
        .unwrap(),
    );
    assert_tamper(after.get("ns", "k"));

    // The next write's reconcile does not absorb it either.
    after.put("ns", "z", b"z", None).unwrap();
    assert!(!index_of(&after, "ns").unwrap().entries.contains_key("k"));
    assert_tamper(after.get("ns", "k"));

    // The old vault's index in place of this one's: every key refuses.
    restore(&new, old_index);
    let restarted = injected(&new, None);
    assert_tamper(restarted.get("ns", "other"));
}

#[test]
fn a_reset_keeps_the_anchor_and_refuses_the_old_vault() {
    let anchor = Arc::new(MemoryAnchor::default());
    let old = fresh_backend();
    let before = injected(&old, Some(&anchor));
    before.put("ns", "k", b"one", None).unwrap();
    before.put("ns", "k", b"two", None).unwrap();
    let old_vault = vault_of(&active_id(&before));
    assert_eq!(anchor.vault_id().unwrap(), Some(old_vault));
    let old_files: Vec<StoragePutInput> = [
        (RESERVED_NAMESPACE, MANIFEST_KEY.to_string()),
        (RESERVED_NAMESPACE, NAMESPACES_KEY.to_string()),
        (RESERVED_NAMESPACE, freshness_key("ns")),
        ("ns", "k".to_string()),
    ]
    .iter()
    .map(|(namespace, key)| snapshot(&old, namespace, key))
    .collect();
    drop(before);

    // The reset: the storage directory is wiped, and the KEK and the
    // anchor stay as they are.
    let wiped = fresh_backend();
    let after = injected(&wiped, Some(&anchor));
    let new_vault = vault_of(&active_id(&after));
    assert_eq!(anchor.vault_id().unwrap(), Some(new_vault));
    // The new vault's first index is epoch 1. Without the reset, the
    // anchor would still hold the old vault's epochs and refuse it.
    after.put("ns", "k", b"fresh", None).unwrap();
    assert_eq!(read(&after, "ns", "k"), b"fresh");
    drop(after);

    // The whole old vault put back, manifest included. Its epochs are
    // higher than the new vault's, so only the vault id catches it.
    for file in old_files {
        restore(&wiped, file);
    }
    let restored = SealedStore::with_anchor(Arc::clone(&wiped), anchor.clone());
    assert!(matches!(
        restored.unseal_with_kek(&KEK),
        Err(SealedStoreError::Tamper { .. })
    ));
    assert!(restored.is_sealed(), "a refused unseal holds no key");
}

#[test]
fn a_vault_made_before_f12_is_rebound_on_first_unseal() {
    let backend = fresh_backend();
    let old = pre_f12_injected(&backend);
    assert_eq!(active_id(&old), "kek-1");
    old.put("other", "k", b"v1", None).unwrap();
    old.put("other", "x", b"x", None).unwrap();
    // A namespace never written since F1: a format-1 record, no index.
    // The release that wrote it registered the namespace, as every put
    // does; the rebind walks the registry, as rotation does.
    put_v1(&old, &backend, "legacy", b"format-1");
    old.register_namespace("ns").unwrap();
    drop(old);

    let store = injected(&backend, None);
    let id = active_id(&store);
    assert_eq!(
        parse_kek_id(&id).map(|(n, v)| (n, v.is_some())),
        Some((2, true))
    );
    assert_eq!(read(&store, "other", "k"), b"v1");
    assert_eq!(read(&store, "other", "x"), b"x");
    assert_eq!(read(&store, "ns", "legacy"), b"format-1");
    // Every envelope moved to the new id, records and indexes alike.
    for (namespace, key) in [
        ("other", "k".to_string()),
        ("other", "x".to_string()),
        ("ns", "legacy".to_string()),
        (RESERVED_NAMESPACE, freshness_key("other")),
    ] {
        assert_eq!(
            kek_id_of(&backend, namespace, &key),
            id,
            "{namespace}/{key}"
        );
    }
    // The entry was renamed, not copied, and the marker is gone.
    let manifest = manifest_of(&backend);
    assert_eq!(manifest.keks.len(), 1);
    assert_eq!(manifest.keks[0].id, id);
    assert!(manifest.rebind.is_none());
    // A second unseal does not rebind again.
    assert_eq!(active_id(&injected(&backend, None)), id);
}

#[test]
fn an_interrupted_rebind_is_resumed() {
    let backend = fresh_backend();
    let old = pre_f12_injected(&backend);
    old.put("ns", "k", b"v", None).unwrap();
    old.put("ns", "j", b"w", None).unwrap();
    drop(old);
    let id = active_id(&injected(&backend, None));

    // Put the vault back in the state a crash during step 4 leaves: the
    // marker still set, and one record still under the old id.
    let record = backend.get("ns", "k").unwrap().unwrap();
    let back = rewrapped_metadata(
        SealedRecordMeta::parse(&record.metadata).unwrap(),
        "ns",
        "k",
        &KEK,
        &id,
        &KEK,
        "kek-1",
    )
    .unwrap();
    restore(
        &backend,
        StoragePutInput::new(
            "ns".to_string(),
            "k".to_string(),
            SEALED_CONTENT_TYPE.to_string(),
            back,
            record.body,
        )
        .unwrap(),
    );
    let manifest_record = backend
        .get(RESERVED_NAMESPACE, MANIFEST_KEY)
        .unwrap()
        .unwrap();
    let mut manifest = Manifest::parse(&manifest_record.metadata).unwrap();
    manifest.rebind = Some(RebindMarker::new(&KEK, "kek-1", &id).unwrap());
    restore(
        &backend,
        StoragePutInput::new(
            RESERVED_NAMESPACE.to_string(),
            MANIFEST_KEY.to_string(),
            MANIFEST_CONTENT_TYPE.to_string(),
            manifest.to_json(),
            Vec::new(),
        )
        .unwrap(),
    );

    let resumed = injected(&backend, None);
    assert_eq!(active_id(&resumed), id);
    assert_eq!(read(&resumed, "ns", "k"), b"v");
    assert_eq!(kek_id_of(&backend, "ns", "k"), id);
    assert!(manifest_of(&backend).rebind.is_none());
}

#[test]
fn a_vault_made_before_f12_under_a_bound_anchor_is_refused() {
    // An anchor that records a vault never accepts one that went back
    // to unbound: that is an older directory put back.
    let backend = fresh_backend();
    drop(pre_f12_injected(&backend));
    let anchor = Arc::new(MemoryAnchor::default());
    anchor.bind_vault(&[7; VAULT_ID_BYTES], false).unwrap();
    let store = SealedStore::with_anchor(Arc::clone(&backend), anchor.clone());
    assert!(matches!(
        store.unseal_with_kek(&KEK),
        Err(SealedStoreError::Tamper { .. })
    ));
    // Refused before anything was rebound.
    assert_eq!(manifest_of(&backend).keks[0].id, "kek-1");
}

#[test]
fn an_anchor_adopts_the_vault_it_first_meets() {
    let backend = fresh_backend();
    drop(pre_f12_injected(&backend));
    let anchor = Arc::new(MemoryAnchor::default());
    let store = injected(&backend, Some(&anchor));
    assert_eq!(
        anchor.vault_id().unwrap(),
        Some(vault_of(&active_id(&store)))
    );

    // A bound vault first opened under an anchor later on.
    let bound = fresh_backend();
    let vault = vault_of(&active_id(&injected(&bound, None)));
    let late = Arc::new(MemoryAnchor::default());
    drop(injected(&bound, Some(&late)));
    assert_eq!(late.vault_id().unwrap(), Some(vault));
}

#[test]
fn a_password_vault_is_rebound_and_unseals_after() {
    let backend = fresh_backend();
    let mut old = SealedStore::new(Arc::clone(&backend));
    old.pre_f12 = true;
    old.init(b"pw", &fast_opts()).unwrap();
    old.put("ns", "k", b"v", None).unwrap();
    drop(old);

    let store = SealedStore::new(Arc::clone(&backend));
    store.unseal(b"pw").unwrap();
    let id = active_id(&store);
    assert!(parse_kek_id(&id).unwrap().1.is_some());
    assert_eq!(read(&store, "ns", "k"), b"v");
    // The renamed entry kept its salt, so the password still unseals.
    let again = SealedStore::new(Arc::clone(&backend));
    again.unseal(b"pw").unwrap();
    assert_eq!(active_id(&again), id);
}

#[test]
fn unsealing_under_a_retired_entry_does_not_rebind() {
    // A pre-F12 vault, rotated, opened with the old password: that is a
    // rotation being resumed, not the active key.
    let backend = fresh_backend();
    let mut old = SealedStore::new(Arc::clone(&backend));
    old.pre_f12 = true;
    old.init(b"old", &fast_opts()).unwrap();
    old.rotate_kek(b"old", b"new").unwrap();
    drop(old);

    let store = SealedStore::new(Arc::clone(&backend));
    store.unseal(b"old").unwrap();
    assert_eq!(active_id(&store), "kek-1");
    assert!(manifest_of(&backend).vault_id().is_none());
    store.unseal(b"new").unwrap();
    assert!(manifest_of(&backend).vault_id().is_some());
}

#[test]
fn kek_ids_parse_strictly() {
    let hex = "00112233445566778899aabbccddeeff";
    assert_eq!(parse_kek_id("kek-3"), Some((3, None)));
    assert_eq!(
        parse_kek_id(&format!("kek-4.{hex}")).map(|(n, v)| (n, v.is_some())),
        Some((4, true))
    );
    for bad in [
        "kek-",
        "kek-x",
        "key-1",
        "kek-1.",
        "kek-1.0011",
        &format!("kek-1.{}", hex.to_uppercase()),
        &format!("kek-1.{hex}00"),
        &format!("kek-+1.{hex}"),
    ] {
        assert_eq!(parse_kek_id(bad), None, "{bad}");
    }
    assert_eq!(kek_id_for(9, None), "kek-9");
}

fn write_manifest(backend: &Arc<dyn StorageBackend>, manifest: &Manifest) {
    restore(
        backend,
        StoragePutInput::new(
            RESERVED_NAMESPACE.to_string(),
            MANIFEST_KEY.to_string(),
            MANIFEST_CONTENT_TYPE.to_string(),
            manifest.to_json(),
            Vec::new(),
        )
        .unwrap(),
    );
}

#[test]
fn a_planted_entry_from_another_vault_is_never_run_as() {
    // Review HIGH-1. The manifest is plain data: someone who can write
    // the storage directory can add entries to it.
    let anchor = Arc::new(MemoryAnchor::default());
    let old = fresh_backend();
    let before = injected(&old, Some(&anchor));
    before.put("ns", "k", b"old-secret", None).unwrap();
    let old_entry = manifest_of(&old).keks[0].clone();
    let old_record = snapshot(&old, "ns", "k");
    let old_index = snapshot(&old, RESERVED_NAMESPACE, &freshness_key("ns"));
    drop(before);

    let new = fresh_backend();
    let after = injected(&new, Some(&anchor));
    after.put("ns", "other", b"current", None).unwrap();
    drop(after);
    restore(&new, old_record);
    restore(&new, old_index);

    // The old vault's own entry, verifier and all, planted as retired.
    let clean = manifest_of(&new);
    let mut manifest = clean.clone();
    manifest.keks.insert(
        0,
        KekEntry {
            status: "retired",
            ..old_entry
        },
    );
    write_manifest(&new, &manifest);
    let store = SealedStore::with_anchor(Arc::clone(&new), anchor.clone());
    assert!(matches!(
        store.unseal_with_kek(&KEK),
        Err(SealedStoreError::Validation { .. })
    ));

    // A pre-F12 entry under the same key: its verifier binds no id, so
    // it could be copied from any pre-F12 vault. It is never run as.
    let legacy = fresh_backend();
    let legacy_entry = {
        drop(pre_f12_injected(&legacy));
        manifest_of(&legacy).keks[0].clone()
    };
    let mut manifest = clean;
    manifest.keks.insert(
        0,
        KekEntry {
            status: "retired",
            ..legacy_entry
        },
    );
    write_manifest(&new, &manifest);
    let store = SealedStore::with_anchor(Arc::clone(&new), anchor.clone());
    store.unseal_with_kek(&KEK).unwrap();
    assert_eq!(parse_kek_id(&active_id(&store)).unwrap().0, 1);
    assert!(parse_kek_id(&active_id(&store)).unwrap().1.is_some());
    assert_tamper(store.get("ns", "k"));
}

#[test]
fn a_renamed_active_entry_does_not_unseal() {
    // The verifier binds the id, so the active entry cannot be relabelled
    // to name another vault, or to look pre-F12 and force a rebind.
    let backend = fresh_backend();
    drop(injected(&backend, None));
    for renamed in [
        format!("kek-1.{}", "ab".repeat(VAULT_ID_BYTES)),
        "kek-1".to_string(),
    ] {
        let mut manifest = manifest_of(&backend);
        let original = manifest.keks[0].id.clone();
        manifest.keks[0].id = renamed.clone();
        write_manifest(&backend, &manifest);
        assert!(
            matches!(
                SealedStore::new(Arc::clone(&backend)).unseal_with_kek(&KEK),
                Err(SealedStoreError::InvalidKek)
            ),
            "{renamed}"
        );
        manifest.keks[0].id = original;
        write_manifest(&backend, &manifest);
    }
}

#[test]
fn a_forged_or_replayed_rebind_marker_is_refused() {
    // Review HIGH-2: an unauthenticated marker would re-wrap any id's
    // envelopes into this vault.
    let backend = fresh_backend();
    let store = injected(&backend, None);
    let id = active_id(&store);
    drop(store);
    let clean = manifest_of(&backend);
    let with_marker = |marker: RebindMarker| {
        let mut manifest = clean.clone();
        manifest.rebind = Some(marker);
        write_manifest(&backend, &manifest);
        SealedStore::new(Arc::clone(&backend)).unseal_with_kek(&KEK)
    };

    // Moving away from another vault's id is not a rebind at all.
    let mut other_vault = RebindMarker::new(&KEK, "kek-1", &id).unwrap();
    other_vault.from = format!("kek-1.{}", "cd".repeat(VAULT_ID_BYTES));
    assert!(matches!(
        with_marker(other_vault),
        Err(SealedStoreError::Validation { .. })
    ));
    // A tag made for another move, or by another key.
    let wrong_move = RebindMarker::new(&KEK, "kek-1", "kek-9").unwrap();
    assert!(matches!(
        with_marker(wrong_move),
        Err(SealedStoreError::Tamper { .. })
    ));
    let wrong_key = RebindMarker::new(&[0x11; KEY_LEN], "kek-1", &id).unwrap();
    assert!(matches!(
        with_marker(wrong_key),
        Err(SealedStoreError::Tamper { .. })
    ));

    // A genuine marker put back after the rebind finished, under an
    // anchor that has since learned the vault.
    let anchored = fresh_backend();
    drop(pre_f12_injected(&anchored));
    let anchor = Arc::new(MemoryAnchor::default());
    let rebound = injected(&anchored, Some(&anchor));
    let rebound_id = active_id(&rebound);
    drop(rebound);
    assert!(anchor.vault_id().unwrap().is_some());
    let mut manifest = manifest_of(&anchored);
    manifest.rebind = Some(RebindMarker::new(&KEK, "kek-1", &rebound_id).unwrap());
    write_manifest(&anchored, &manifest);
    assert!(matches!(
        SealedStore::with_anchor(Arc::clone(&anchored), anchor.clone()).unseal_with_kek(&KEK),
        Err(SealedStoreError::Tamper { .. })
    ));
}

#[test]
fn the_loser_of_a_concurrent_rebind_moves_to_the_new_id() {
    // Review MEDIUM-1: a process that matched the old entry, then lost
    // the manifest CAS, must not keep running under the old id.
    let backend = fresh_backend();
    drop(pre_f12_injected(&backend));
    let winner = active_id(&injected(&backend, None));
    let loser = SealedStore::new(Arc::clone(&backend));
    loser
        .complete_unseal("kek-1".to_string(), Zeroizing::new(KEK))
        .unwrap();
    assert_eq!(active_id(&loser), winner);
    loser.put("fresh", "k", b"v", None).unwrap();
    assert_eq!(kek_id_of(&backend, "fresh", "k"), winner);
}

#[test]
fn deleting_only_the_manifest_does_not_start_a_new_vault() {
    // Review MEDIUM-3: before, `init` would have run over the rest of
    // the vault, reset the anchor, and made every secret unreadable
    // without an error.
    let anchor = Arc::new(MemoryAnchor::default());
    let backend = fresh_backend();
    let store = injected(&backend, Some(&anchor));
    store.put("ns", "k", b"v", None).unwrap();
    let vault = anchor.vault_id().unwrap();
    drop(store);
    let manifest = snapshot(&backend, RESERVED_NAMESPACE, MANIFEST_KEY);
    backend
        .delete(RESERVED_NAMESPACE, MANIFEST_KEY, None)
        .unwrap();

    let reopened = SealedStore::with_anchor(Arc::clone(&backend), anchor.clone());
    assert!(!reopened.status().unwrap().initialized);
    assert!(matches!(
        reopened.init_with_kek(&KEK),
        Err(SealedStoreError::Tamper { .. })
    ));
    assert_eq!(anchor.vault_id().unwrap(), vault, "the anchor is untouched");
    // Putting the manifest back recovers the vault.
    restore(&backend, manifest);
    let recovered = injected(&backend, Some(&anchor));
    assert_eq!(read(&recovered, "ns", "k"), b"v");
}

#[test]
fn a_pre_f12_manifest_cannot_carry_a_vault_bound_entry() {
    // Second-review LOW-A: a bound entry in a pre-F12 manifest can only
    // be another vault's, planted to be run as.
    let bound = fresh_backend();
    drop(injected(&bound, None));
    let foreign = manifest_of(&bound).keks[0].clone();
    let legacy = fresh_backend();
    drop(pre_f12_injected(&legacy));
    let mut manifest = manifest_of(&legacy);
    // With the active verifier broken, the planted entry is the only one
    // the key opens, so without the parse rule the store would run as it.
    manifest.keks[0].verifier_tag[0] ^= 1;
    manifest.keks.push(KekEntry {
        status: "retired",
        ..foreign
    });
    write_manifest(&legacy, &manifest);
    assert!(matches!(
        SealedStore::new(Arc::clone(&legacy)).unseal_with_kek(&KEK),
        Err(SealedStoreError::Validation { .. })
    ));
}

#[test]
fn a_record_under_a_pre_f12_retired_id_does_not_block_a_bound_namespace() {
    // Second-review LOW-C: a bound vault can never run as a pre-F12 id
    // again, so a v1 record under one is junk, not a rotation to resume.
    let backend = fresh_backend();
    let mut old = SealedStore::new(Arc::clone(&backend));
    old.pre_f12 = true;
    old.init(b"old", &fast_opts()).unwrap();
    put_v1(&old, &backend, "stranded", b"under kek-1");
    old.register_namespace("ns").unwrap();
    old.rotate_kek(b"old", b"new").unwrap();
    // Put the record back under the retired id, as an interrupted
    // rotation would have left it.
    drop(old);
    let mut legacy = SealedStore::new(Arc::clone(&backend));
    legacy.pre_f12 = true;
    legacy.unseal(b"old").unwrap();
    put_v1(&legacy, &backend, "stranded", b"under kek-1");
    drop(legacy);

    let store = SealedStore::new(Arc::clone(&backend));
    store.unseal(b"new").unwrap();
    assert!(manifest_of(&backend).vault_id().is_some());
    // The first write migrates the namespace and skips the record.
    store.put("ns", "k", b"v", None).unwrap();
    assert_eq!(read(&store, "ns", "k"), b"v");
    assert_tamper(store.get("ns", "stranded"));
}
