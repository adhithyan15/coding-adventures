use super::*;
use coding_adventures_vault_records::{
    ApiKey, Card, DatabaseCredential, Login, SecureNote, TotpSeed,
};

fn operation(byte: u8) -> OperationId {
    OperationId::new([byte; 32])
}

fn indexed_operation(index: usize) -> OperationId {
    let mut bytes = [0u8; 32];
    bytes[..8].copy_from_slice(&(index as u64).to_be_bytes());
    OperationId::new(bytes)
}

fn login(password: &str) -> AnyRecord {
    AnyRecord::Login(Login {
        title: "Example".into(),
        username: "ada@example.test".into(),
        password: password.into(),
        urls: vec!["https://example.test".into()],
        notes: Some("fixture notes".into()),
    })
}

fn document(id: u8, revision: u8, password: &str) -> ItemCandidate {
    let mut tags = ObservedSet::new();
    tags.add("work".to_string(), operation(revision)).unwrap();
    let document = ItemDocument::new(
        ItemId::new([id; 16]),
        ContentType::new(LOGIN_V1).unwrap(),
        10,
        20,
        LwwRegister::new(false, 20, operation(revision)),
        ObservedSet::new(),
        tags,
        login(password),
        ObservedSet::new(),
        BTreeMap::new(),
    )
    .unwrap();
    ItemCandidate::new(
        RevisionId::new([revision; 32]),
        [],
        ItemState::Live(Box::new(document)),
    )
    .unwrap()
}

#[test]
fn identifier_round_trips_are_canonical_and_redacted() {
    let item = ItemId::new([0xabu8; 16]);
    let rendered = item.to_user_string();
    assert_eq!(rendered.len(), 26);
    assert_eq!(ItemId::from_user_string(&rendered), Ok(item));
    assert_eq!(format!("{item}"), "<redacted ItemId>");
    assert_eq!(format!("{item:?}"), "ItemId(<redacted>)");
    assert_eq!(
        ItemId::from_user_string(&rendered.to_ascii_lowercase()),
        Err(DomainError::InvalidIdentifier)
    );
    let mut noncanonical = rendered;
    noncanonical.replace_range(25..26, "Z");
    assert_eq!(
        ItemId::from_user_string(&noncanonical),
        Err(DomainError::InvalidIdentifier)
    );
}

#[test]
fn all_identifier_widths_round_trip() {
    macro_rules! check {
        ($type:ident, $size:expr, $byte:expr) => {{
            let id = $type::new([$byte; $size]);
            assert_eq!($type::from_user_string(&id.to_user_string()), Ok(id));
        }};
    }
    check!(CollectionId, 16, 1);
    check!(AttachmentId, 16, 2);
    check!(AttachmentManifestId, 32, 6);
    check!(ConflictId, 16, 3);
    check!(RevisionId, 32, 4);
    check!(OperationId, 32, 5);
}

#[test]
fn content_types_are_bounded_and_redacted() {
    let value = ContentType::new("vault/login/v1").unwrap();
    assert_eq!(value.as_str(), "vault/login/v1");
    assert!(!format!("{value:?}").contains("login"));
    assert_eq!(
        ContentType::new("Vault/Login/V1"),
        Err(DomainError::InvalidContentType)
    );
    assert_eq!(
        ContentType::new("bad type"),
        Err(DomainError::InvalidContentType)
    );
    assert_eq!(
        ContentType::new("x".repeat(129)),
        Err(DomainError::InvalidContentType)
    );
}

#[test]
fn observed_set_supports_remove_and_readd() {
    let mut set = ObservedSet::new();
    set.add("a".to_string(), operation(1)).unwrap();
    assert!(set.contains(&"a".to_string()));
    assert!(set.remove(&"a".to_string()));
    assert!(!set.contains(&"a".to_string()));
    set.add("a".to_string(), operation(2)).unwrap();
    assert!(set.contains(&"a".to_string()));
    assert_eq!(set.len(), 1);
}

#[test]
fn observed_set_merge_obeys_crdt_laws() {
    let mut a = ObservedSet::new();
    a.add("a".to_string(), operation(1)).unwrap();
    let mut b = ObservedSet::new();
    b.add("b".to_string(), operation(2)).unwrap();
    let mut c = ObservedSet::new();
    c.add("c".to_string(), operation(3)).unwrap();
    assert_eq!(a.merge(&a).unwrap(), a);
    assert_eq!(a.merge(&b).unwrap(), b.merge(&a).unwrap());
    assert_eq!(
        a.merge(&b).unwrap().merge(&c).unwrap(),
        a.merge(&b.merge(&c).unwrap()).unwrap()
    );
}

#[test]
fn observed_remove_wins_for_observed_add_after_merge() {
    let mut source = ObservedSet::new();
    source.add("a".to_string(), operation(1)).unwrap();
    let mut removed = source.clone();
    removed.remove(&"a".to_string());
    assert!(!source.merge(&removed).unwrap().contains(&"a".to_string()));
}

#[test]
fn observed_set_enforces_retained_wire_bounds_and_operation_uniqueness() {
    let mut values = ObservedSet::new();
    for index in 0..MAX_OBSERVED_VALUES {
        assert_eq!(
            values.add(format!("value-{index}"), indexed_operation(index)),
            Ok(true)
        );
    }
    assert_eq!(values.retained_value_count(), MAX_OBSERVED_VALUES);
    assert_eq!(
        values.add(
            "one-value-too-many".to_string(),
            indexed_operation(MAX_OBSERVED_VALUES)
        ),
        Err(DomainError::BoundExceeded)
    );

    let mut operations = ObservedSet::new();
    for index in 0..MAX_OBSERVED_ADD_OPERATIONS {
        assert_eq!(
            operations.add("value".to_string(), indexed_operation(index)),
            Ok(true)
        );
    }
    assert_eq!(
        operations.add(
            "value".to_string(),
            indexed_operation(MAX_OBSERVED_ADD_OPERATIONS)
        ),
        Err(DomainError::BoundExceeded)
    );
    assert_eq!(
        operations.add_operation_count(),
        MAX_OBSERVED_ADD_OPERATIONS
    );
    assert!(operations.remove(&"value".to_string()));
    assert_eq!(operations.tombstone_count(), MAX_OBSERVED_TOMBSTONES);

    let mut collision = ObservedSet::new();
    assert_eq!(collision.add("a".to_string(), operation(1)), Ok(true));
    assert_eq!(collision.add("a".to_string(), operation(1)), Ok(false));
    assert_eq!(
        collision.add("b".to_string(), operation(1)),
        Err(DomainError::InvalidObservedSet)
    );
}

#[test]
fn exact_removal_reconstruction_rejects_dangling_operations() {
    let mut set = ObservedSet::new();
    set.add("a".to_string(), operation(1)).unwrap();
    set.add("a".to_string(), operation(2)).unwrap();
    assert_eq!(
        set.observe_removal(&"a".to_string(), operation(1)),
        Ok(true)
    );
    assert_eq!(
        set.observe_removal(&"a".to_string(), operation(1)),
        Ok(false)
    );
    assert!(set.contains(&"a".to_string()));
    assert_eq!(set.tombstone_count(), 1);
    assert_eq!(
        set.observe_removal(&"a".to_string(), operation(3)),
        Err(DomainError::InvalidObservedSet)
    );
    assert_eq!(
        set.observe_removal(&"missing".to_string(), operation(1)),
        Err(DomainError::InvalidObservedSet)
    );
}

#[test]
fn retained_observations_round_trip_without_resurrection() {
    let mut source = ObservedSet::new();
    source.add("a".to_string(), operation(1)).unwrap();
    source.add("a".to_string(), operation(2)).unwrap();
    source.add("b".to_string(), operation(3)).unwrap();
    source.remove(&"a".to_string());
    source.add("a".to_string(), operation(4)).unwrap();
    source.remove(&"b".to_string());

    let mut reconstructed = ObservedSet::new();
    for value in source.retained_values() {
        for operation in source.retained_add_operations(value) {
            reconstructed.add(value.clone(), operation).unwrap();
        }
        for operation in source.retained_removal_operations(value) {
            reconstructed.observe_removal(value, operation).unwrap();
        }
    }

    assert_eq!(reconstructed, source);
    assert!(reconstructed.contains(&"a".to_string()));
    assert!(!reconstructed.contains(&"b".to_string()));
    assert!(source
        .retained_add_operations(&"missing".to_string())
        .next()
        .is_none());
    assert!(source
        .retained_removal_operations(&"missing".to_string())
        .next()
        .is_none());
}

#[test]
fn observed_set_merge_rejects_combined_operation_amplification() {
    let mut left = ObservedSet::new();
    let mut right = ObservedSet::new();
    for index in 0..600 {
        left.add("value".to_string(), indexed_operation(index))
            .unwrap();
        right
            .add("value".to_string(), indexed_operation(index + 600))
            .unwrap();
    }
    assert_eq!(left.merge(&right), Err(DomainError::BoundExceeded));
}

#[test]
fn compaction_requires_stability_and_preserves_readds() {
    let mut set = ObservedSet::new();
    set.add("a".to_string(), operation(1)).unwrap();
    set.remove(&"a".to_string());
    set.add("a".to_string(), operation(2)).unwrap();
    set.add("b".to_string(), operation(3)).unwrap();
    set.remove(&"b".to_string());

    assert_eq!(
        set.compact_stable_removals(|candidate| candidate == operation(1)),
        1
    );
    assert!(set.contains(&"a".to_string()));
    assert!(!set.contains(&"b".to_string()));
    assert_eq!(set.add_operation_count(), 2);
    assert_eq!(set.tombstone_count(), 1);
    assert_eq!(set.retained_value_count(), 2);

    assert_eq!(set.compact_stable_removals(|_| true), 1);
    assert_eq!(set.values(), vec![&"a".to_string()]);
    assert_eq!(set.retained_value_count(), 1);
    assert_eq!(set.add_operation_count(), 1);
    assert_eq!(set.tombstone_count(), 0);
}

#[test]
fn lww_uses_operation_as_clock_tie_breaker() {
    let left = LwwRegister::new(false, 10, operation(1));
    let right = LwwRegister::new(true, 10, operation(2));
    assert!(*left.merge(&right).value());
    assert_eq!(left.merge(&right), right.merge(&left));
}

#[test]
fn document_rejects_schema_timestamp_and_tag_errors() {
    let wrong_schema = ItemDocument::new(
        ItemId::new([1; 16]),
        ContentType::new(SECURE_NOTE_V1).unwrap(),
        1,
        1,
        LwwRegister::new(false, 1, operation(1)),
        ObservedSet::new(),
        ObservedSet::new(),
        login("secret"),
        ObservedSet::new(),
        BTreeMap::new(),
    );
    assert_eq!(wrong_schema.unwrap_err(), DomainError::SchemaMismatch);

    let bad_timestamp = ItemDocument::new(
        ItemId::new([1; 16]),
        ContentType::new(LOGIN_V1).unwrap(),
        2,
        1,
        LwwRegister::new(false, 1, operation(1)),
        ObservedSet::new(),
        ObservedSet::new(),
        login("secret"),
        ObservedSet::new(),
        BTreeMap::new(),
    );
    assert_eq!(bad_timestamp.unwrap_err(), DomainError::InvalidTimestamp);

    let mut tags = ObservedSet::new();
    tags.add("bad\ntag".to_string(), operation(2)).unwrap();
    let bad_tag = ItemDocument::new(
        ItemId::new([1; 16]),
        ContentType::new(LOGIN_V1).unwrap(),
        1,
        1,
        LwwRegister::new(false, 1, operation(1)),
        ObservedSet::new(),
        tags,
        login("secret"),
        ObservedSet::new(),
        BTreeMap::new(),
    );
    assert_eq!(bad_tag.unwrap_err(), DomainError::InvalidTag);
}

#[test]
fn document_enforces_membership_bounds() {
    let mut tags = ObservedSet::new();
    for index in 0..=MAX_TAGS {
        tags.add(format!("tag-{index}"), OperationId::new([index as u8; 32]))
            .unwrap();
    }
    let result = ItemDocument::new(
        ItemId::new([1; 16]),
        ContentType::new(LOGIN_V1).unwrap(),
        1,
        1,
        LwwRegister::new(false, 1, operation(1)),
        ObservedSet::new(),
        tags,
        login("secret"),
        ObservedSet::new(),
        BTreeMap::new(),
    );
    assert_eq!(result.unwrap_err(), DomainError::BoundExceeded);
}

fn attachment_document(
    attachments: ObservedSet<AttachmentId>,
    manifests: BTreeMap<AttachmentId, AttachmentManifestId>,
) -> Result<ItemDocument, DomainError> {
    ItemDocument::new(
        ItemId::new([1; 16]),
        ContentType::new(LOGIN_V1).unwrap(),
        1,
        1,
        LwwRegister::new(false, 1, operation(1)),
        ObservedSet::new(),
        ObservedSet::new(),
        login("secret"),
        attachments,
        manifests,
    )
}

/// VLT-PM47 §4.7. Membership and manifest references are one fact stored
/// twice, so both directions of disagreement have to be refused, and the
/// key set has to be the *retained* one — a removed attachment that a
/// later merge resurrects must still know where its bytes are.
#[test]
fn document_requires_a_manifest_for_exactly_every_retained_attachment() {
    let id = AttachmentId::new([9; 16]);
    let manifest = AttachmentManifestId::new([3; 32]);
    let mut attachments = ObservedSet::new();
    attachments.add(id, operation(2)).unwrap();

    let mut references = BTreeMap::new();
    references.insert(id, manifest);
    let document = attachment_document(attachments.clone(), references.clone()).unwrap();
    assert_eq!(document.attachment_manifests().get(&id), Some(&manifest));

    assert_eq!(
        attachment_document(attachments.clone(), BTreeMap::new()).unwrap_err(),
        DomainError::AttachmentManifestMismatch,
        "membership with no manifest names bytes nobody can find"
    );
    assert_eq!(
        attachment_document(ObservedSet::new(), references.clone()).unwrap_err(),
        DomainError::AttachmentManifestMismatch,
        "a manifest with no membership points at bytes nothing claims"
    );

    let mut wrong_key = BTreeMap::new();
    wrong_key.insert(AttachmentId::new([10; 16]), manifest);
    assert_eq!(
        attachment_document(attachments.clone(), wrong_key).unwrap_err(),
        DomainError::AttachmentManifestMismatch,
        "an equal count is not an equal key set"
    );

    // Removal hides the value from `values()` but retains it on the wire,
    // so the reference must survive the removal too.
    let mut removed = attachments.clone();
    removed.remove(&id);
    assert!(removed.values().is_empty());
    assert_eq!(
        attachment_document(removed.clone(), BTreeMap::new()).unwrap_err(),
        DomainError::AttachmentManifestMismatch
    );
    assert!(attachment_document(removed, references).is_ok());
}

/// Two replicas that both know an immutable attachment id necessarily know
/// the same immutable manifest address, so a disagreement is a fault and
/// not a conflict a person could be asked to resolve.
#[test]
fn merging_attachment_manifests_unions_and_refuses_divergence() {
    let shared = AttachmentId::new([1; 16]);
    let only_right = AttachmentId::new([2; 16]);
    let manifest = AttachmentManifestId::new([7; 32]);

    let mut left = BTreeMap::new();
    left.insert(shared, manifest);
    let mut right = BTreeMap::new();
    right.insert(shared, manifest);
    right.insert(only_right, AttachmentManifestId::new([8; 32]));

    let merged = merge_attachment_manifests(&left, &right).unwrap();
    assert_eq!(merged.len(), 2);
    assert_eq!(merge_attachment_manifests(&right, &left).unwrap(), merged);

    let mut divergent = BTreeMap::new();
    divergent.insert(shared, AttachmentManifestId::new([9; 32]));
    assert_eq!(
        merge_attachment_manifests(&left, &divergent).unwrap_err(),
        DomainError::AttachmentManifestMismatch
    );
    assert_eq!(
        DomainError::AttachmentManifestMismatch.to_string(),
        "vault-pm-domain: attachment manifest reference mismatch"
    );
}

#[test]
fn document_debug_omits_identifiers_and_secrets() {
    let candidate = document(7, 9, "needle-password");
    let debug = format!("{candidate:?}");
    assert!(!debug.contains("needle-password"));
    assert!(!debug.contains(&candidate.item_id().to_user_string()));
    assert!(debug.contains("<redacted>"));
}

#[test]
fn causal_selection_and_same_validation_are_deterministic() {
    let left = document(1, 1, "same");
    let right = document(1, 2, "same");
    assert!(matches!(
        merge_candidates(
            &left,
            &right,
            CausalRelation::RightDescends,
            RevisionId::new([3; 32]),
            ConflictId::new([4; 16]),
            30,
        )
        .unwrap(),
        MergeDecision::Selected(candidate) if candidate.revision_id() == right.revision_id()
    ));
    assert_eq!(
        merge_candidates(
            &left,
            &right,
            CausalRelation::Same,
            RevisionId::new([3; 32]),
            ConflictId::new([4; 16]),
            30,
        ),
        Err(DomainError::InvalidConflict)
    );
}

#[test]
fn concurrent_equal_payloads_auto_merge_metadata() {
    let left = document(1, 1, "same");
    let mut right = document(1, 2, "same");
    if let ItemState::Live(value) = &mut right.state {
        value.tags.add("personal".into(), operation(8)).unwrap();
        value.favorite = LwwRegister::new(true, 21, operation(9));
        value.updated_at_ms = 21;
    }
    let decision = merge_candidates(
        &left,
        &right,
        CausalRelation::Concurrent,
        RevisionId::new([3; 32]),
        ConflictId::new([4; 16]),
        30,
    )
    .unwrap();
    let MergeDecision::AutoMerged(candidate) = decision else {
        panic!("expected automatic merge");
    };
    assert_eq!(candidate.causal_parents().len(), 2);
    let ItemState::Live(merged) = candidate.state() else {
        panic!("expected live merge");
    };
    assert_eq!(merged.tags().len(), 2);
    assert!(*merged.favorite().value());
}

#[test]
fn concurrent_secret_edits_preserve_both_candidates() {
    let left = document(1, 1, "left-secret");
    let right = document(1, 2, "right-secret");
    let decision = merge_candidates(
        &left,
        &right,
        CausalRelation::Concurrent,
        RevisionId::new([3; 32]),
        ConflictId::new([4; 16]),
        30,
    )
    .unwrap();
    let MergeDecision::Conflict(conflict) = decision else {
        panic!("expected conflict");
    };
    assert_eq!(conflict.left().revision_id(), left.revision_id());
    assert_eq!(conflict.right().revision_id(), right.revision_id());
    let debug = format!("{conflict:?}");
    assert!(!debug.contains("left-secret"));
    assert!(!debug.contains("right-secret"));
}

#[test]
fn delete_edit_race_is_a_retained_conflict() {
    let live = document(1, 1, "secret");
    let deleted = ItemCandidate::new(
        RevisionId::new([2; 32]),
        [],
        ItemState::Tombstone(Tombstone {
            item_id: ItemId::new([1; 16]),
            deleted_at_ms: 25,
        }),
    )
    .unwrap();
    assert!(matches!(
        merge_candidates(
            &live,
            &deleted,
            CausalRelation::Concurrent,
            RevisionId::new([3; 32]),
            ConflictId::new([4; 16]),
            30,
        )
        .unwrap(),
        MergeDecision::Conflict(_)
    ));
}

#[test]
fn concurrent_tombstones_select_by_time_then_revision() {
    let make = |revision, deleted_at_ms| {
        ItemCandidate::new(
            RevisionId::new([revision; 32]),
            [],
            ItemState::Tombstone(Tombstone {
                item_id: ItemId::new([1; 16]),
                deleted_at_ms,
            }),
        )
        .unwrap()
    };
    let left = make(1, 20);
    let right = make(2, 20);
    assert!(matches!(
        merge_candidates(
            &left,
            &right,
            CausalRelation::Concurrent,
            RevisionId::new([3; 32]),
            ConflictId::new([4; 16]),
            30,
        )
        .unwrap(),
        MergeDecision::Selected(candidate) if candidate.revision_id() == right.revision_id()
    ));
}

#[test]
fn conflict_resolution_retains_candidates_and_is_one_shot() {
    let left = document(1, 1, "left");
    let right = document(1, 2, "right");
    let MergeDecision::Conflict(mut conflict) = merge_candidates(
        &left,
        &right,
        CausalRelation::Concurrent,
        RevisionId::new([3; 32]),
        ConflictId::new([4; 16]),
        30,
    )
    .unwrap() else {
        panic!("expected conflict");
    };
    conflict.resolve(RevisionId::new([5; 32]), 31).unwrap();
    assert!(matches!(conflict.state(), ConflictState::Resolved { .. }));
    assert_eq!(conflict.left().revision_id(), left.revision_id());
    assert_eq!(conflict.right().revision_id(), right.revision_id());
    assert_eq!(
        conflict.resolve(RevisionId::new([6; 32]), 32),
        Err(DomainError::InvalidConflict)
    );
}

#[test]
fn redacted_login_view_never_copies_secret_values() {
    let candidate = document(1, 1, "needle-password");
    let ItemState::Live(document) = candidate.state() else {
        panic!("expected live item");
    };
    let view = RedactedItemView::from_document(document).unwrap();
    let debug = format!("{view:?}");
    assert!(!debug.contains("needle-password"));
    assert!(!debug.contains("ada@example.test"));
    assert!(!debug.contains("https://example.test"));
    let RedactedRecordView::Login { password, .. } = &view.record else {
        panic!("expected login view");
    };
    assert_eq!(password.to_string(), "<redacted>");
}

#[test]
fn redacted_secure_note_and_opaque_views_omit_payloads() {
    let note = AnyRecord::SecureNote(SecureNote {
        title: "title".into(),
        body: "needle-note-body".into(),
    });
    let note_view = RedactedRecordView::from_record(&note).unwrap();
    assert!(!format!("{note_view:?}").contains("needle-note-body"));

    let opaque = AnyRecord::Opaque {
        content_type: "example/future/v1".into(),
        payload_bytes: b"needle-opaque-secret".to_vec(),
    };
    let opaque_view = RedactedRecordView::from_record(&opaque).unwrap();
    let RedactedRecordView::Opaque { payload_bytes, .. } = &opaque_view else {
        panic!("expected opaque view");
    };
    assert_eq!(*payload_bytes, 20);

    let invalid_opaque = AnyRecord::Opaque {
        content_type: "INVALID TYPE".into(),
        payload_bytes: vec![1, 2, 3],
    };
    assert_eq!(
        RedactedRecordView::from_record(&invalid_opaque),
        Err(DomainError::InvalidContentType)
    );
}

#[test]
fn every_redacted_record_variant_replaces_secret_fields() {
    let card = AnyRecord::Card(Card {
        title: "Personal".into(),
        holder: "Ada".into(),
        number: "4111111111111111".into(),
        expiry_month: 12,
        expiry_year: 2030,
        cvv: "needle-cvv".into(),
        billing_zip: Some("12345".into()),
    });
    let card_view = RedactedRecordView::from_record(&card).unwrap();
    assert!(matches!(
        &card_view,
        RedactedRecordView::Card { last_four, number: RedactedSecret, cvv: RedactedSecret, .. }
            if last_four == "1111"
    ));
    assert!(!format!("{card_view:?}").contains("needle-cvv"));

    let totp = AnyRecord::TotpSeed(TotpSeed {
        label: "Example".into(),
        issuer: Some("Issuer".into()),
        secret: b"needle-totp-seed".to_vec(),
        algorithm: "SHA1".into(),
        digits: 6,
        period: 30,
    });
    assert!(matches!(
        RedactedRecordView::from_record(&totp).unwrap(),
        RedactedRecordView::TotpSeed {
            secret: RedactedSecret,
            ..
        }
    ));

    let api = AnyRecord::ApiKey(ApiKey {
        label: "API".into(),
        service: "example.test".into(),
        token: "needle-api-token".into(),
        scopes: vec!["read".into()],
        expires_at: Some(100),
    });
    assert!(matches!(
        RedactedRecordView::from_record(&api).unwrap(),
        RedactedRecordView::ApiKey {
            token: RedactedSecret,
            ..
        }
    ));

    let database = AnyRecord::DatabaseCredential(DatabaseCredential {
        label: "DB".into(),
        engine: "postgres".into(),
        host: "db.example.test".into(),
        port: 5432,
        database: Some("app".into()),
        username: "ada".into(),
        password: "needle-db-password".into(),
        lease_id: Some("needle-lease".into()),
        expires_at: Some(200),
    });
    let database_view = RedactedRecordView::from_record(&database).unwrap();
    assert!(matches!(
        &database_view,
        RedactedRecordView::DatabaseCredential {
            password: RedactedSecret,
            has_lease_id: true,
            ..
        }
    ));
    let debug = format!("{database_view:?}");
    assert!(!debug.contains("needle-db-password"));
    assert!(!debug.contains("needle-lease"));
}

#[test]
fn public_accessors_and_formatters_remain_explicit_and_redacted() {
    assert_eq!(
        ItemId::from_user_string("short"),
        Err(DomainError::InvalidIdentifier)
    );
    assert_eq!(
        ItemId::from_user_string("0000000000000000000000000é"),
        Err(DomainError::InvalidIdentifier)
    );
    macro_rules! check_id {
        ($type:ident, $size:expr, $byte:expr) => {{
            let id = $type::new([$byte; $size]);
            assert_eq!(id.as_bytes(), &[$byte; $size]);
            assert!(format!("{id}").contains("redacted"));
            assert!(format!("{id:?}").contains("redacted"));
        }};
    }
    check_id!(ItemId, 16, 1);
    check_id!(CollectionId, 16, 2);
    check_id!(AttachmentId, 16, 3);
    check_id!(AttachmentManifestId, 32, 7);
    check_id!(ConflictId, 16, 4);
    check_id!(RevisionId, 32, 5);
    check_id!(OperationId, 32, 6);

    let content_type = ContentType::new(LOGIN_V1).unwrap();
    assert_eq!(content_type.to_string(), "<redacted content type>");

    let mut set = ObservedSet::new();
    assert!(set.is_empty());
    assert!(!set.remove(&"missing".to_string()));
    set.add("visible-only-explicitly".to_string(), operation(1))
        .unwrap();
    assert_eq!(set.values(), vec![&"visible-only-explicitly".to_string()]);
    let set_debug = format!("{set:?}");
    assert!(set_debug.contains("present_count"));
    assert!(!set_debug.contains("visible-only-explicitly"));

    let favorite = LwwRegister::new(true, 10, operation(2));
    assert_eq!(favorite.updated_at_ms(), 10);
    assert_eq!(favorite.operation(), operation(2));
    assert!(!format!("{favorite:?}").contains("true"));
    assert_eq!(format!("{:?}", RedactedSecret), "<redacted>");
}

#[test]
fn every_vlt02_schema_validates_as_an_item_document() {
    let records = [
        (
            AnyRecord::SecureNote(SecureNote {
                title: "note".into(),
                body: "secret note".into(),
            }),
            SECURE_NOTE_V1,
        ),
        (
            AnyRecord::Card(Card {
                title: "card".into(),
                holder: "Ada".into(),
                number: "4111111111111111".into(),
                expiry_month: 1,
                expiry_year: 2030,
                cvv: "123".into(),
                billing_zip: None,
            }),
            CARD_V1,
        ),
        (
            AnyRecord::TotpSeed(TotpSeed {
                label: "totp".into(),
                issuer: None,
                secret: vec![1, 2, 3],
                algorithm: "SHA1".into(),
                digits: 6,
                period: 30,
            }),
            TOTP_SEED_V1,
        ),
        (
            AnyRecord::ApiKey(ApiKey {
                label: "api".into(),
                service: "example.test".into(),
                token: "token".into(),
                scopes: vec![],
                expires_at: None,
            }),
            API_KEY_V1,
        ),
        (
            AnyRecord::DatabaseCredential(DatabaseCredential {
                label: "database".into(),
                engine: "postgres".into(),
                host: "localhost".into(),
                port: 5432,
                database: None,
                username: "ada".into(),
                password: "password".into(),
                lease_id: None,
                expires_at: None,
            }),
            DATABASE_CREDENTIAL_V1,
        ),
        (
            AnyRecord::Opaque {
                content_type: "example/future/v1".into(),
                payload_bytes: vec![7, 8, 9],
            },
            "example/future/v1",
        ),
    ];
    for (index, (record, schema)) in records.into_iter().enumerate() {
        let document = ItemDocument::new(
            ItemId::new([index as u8; 16]),
            ContentType::new(schema).unwrap(),
            1,
            1,
            LwwRegister::new(false, 1, operation(index as u8)),
            ObservedSet::new(),
            ObservedSet::new(),
            record,
            ObservedSet::new(),
            BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(document.schema().as_str(), schema);
    }

    let mut tags = ObservedSet::new();
    tags.add("retired".into(), operation(20)).unwrap();
    tags.remove(&"retired".to_string());
    let document = ItemDocument::new(
        ItemId::new([8; 16]),
        ContentType::new(LOGIN_V1).unwrap(),
        1,
        1,
        LwwRegister::new(false, 1, operation(21)),
        ObservedSet::new(),
        tags,
        login("needle"),
        ObservedSet::new(),
        BTreeMap::new(),
    )
    .unwrap();
    let debug = format!("{document:?}");
    assert!(!debug.contains("needle"));
    assert!(!debug.contains(LOGIN_V1));
}

#[test]
fn candidate_validation_and_merge_error_branches_are_closed() {
    let revision = RevisionId::new([1; 32]);
    assert_eq!(
        ItemCandidate::new(
            revision,
            [revision],
            ItemState::Tombstone(Tombstone {
                item_id: ItemId::new([1; 16]),
                deleted_at_ms: 1,
            }),
        ),
        Err(DomainError::InvalidConflict)
    );
    let too_many_parents =
        (0..=MAX_CAUSAL_PARENTS).map(|index| RevisionId::new([index as u8 + 2; 32]));
    assert_eq!(
        ItemCandidate::new(
            revision,
            too_many_parents,
            ItemState::Tombstone(Tombstone {
                item_id: ItemId::new([1; 16]),
                deleted_at_ms: 1,
            }),
        ),
        Err(DomainError::BoundExceeded)
    );

    let left = document(1, 1, "same");
    let other_item = document(2, 2, "same");
    assert_eq!(
        merge_candidates(
            &left,
            &other_item,
            CausalRelation::Concurrent,
            RevisionId::new([3; 32]),
            ConflictId::new([4; 16]),
            30,
        ),
        Err(DomainError::IdentityMismatch)
    );

    let note_document = ItemDocument::new(
        ItemId::new([1; 16]),
        ContentType::new(SECURE_NOTE_V1).unwrap(),
        1,
        1,
        LwwRegister::new(false, 1, operation(5)),
        ObservedSet::new(),
        ObservedSet::new(),
        AnyRecord::SecureNote(SecureNote {
            title: "note".into(),
            body: "body".into(),
        }),
        ObservedSet::new(),
        BTreeMap::new(),
    )
    .unwrap();
    let note = ItemCandidate::new(
        RevisionId::new([2; 32]),
        [],
        ItemState::Live(Box::new(note_document)),
    )
    .unwrap();
    assert_eq!(
        merge_candidates(
            &left,
            &note,
            CausalRelation::Concurrent,
            RevisionId::new([3; 32]),
            ConflictId::new([4; 16]),
            30,
        ),
        Err(DomainError::IdentityMismatch)
    );

    assert!(matches!(
        merge_candidates(
            &left,
            &left,
            CausalRelation::Same,
            RevisionId::new([3; 32]),
            ConflictId::new([4; 16]),
            30,
        )
        .unwrap(),
        MergeDecision::Selected(_)
    ));
    assert!(matches!(
        merge_candidates(
            &left,
            &note,
            CausalRelation::LeftDescends,
            RevisionId::new([3; 32]),
            ConflictId::new([4; 16]),
            30,
        ),
        Err(DomainError::IdentityMismatch)
    ));

    let same_revision_different_payload = document(1, 1, "different");
    assert_eq!(
        merge_candidates(
            &left,
            &same_revision_different_payload,
            CausalRelation::Concurrent,
            RevisionId::new([3; 32]),
            ConflictId::new([4; 16]),
            30,
        ),
        Err(DomainError::InvalidConflict)
    );
}

#[test]
fn conflict_metadata_and_debug_paths_preserve_both_sides() {
    let left = document(1, 1, "left");
    let right = document(1, 2, "right");
    let MergeDecision::Conflict(mut conflict) = merge_candidates(
        &left,
        &right,
        CausalRelation::Concurrent,
        RevisionId::new([3; 32]),
        ConflictId::new([4; 16]),
        30,
    )
    .unwrap() else {
        panic!("expected conflict");
    };
    assert_eq!(conflict.id(), ConflictId::new([4; 16]));
    assert_eq!(conflict.item_id(), ItemId::new([1; 16]));
    assert_eq!(conflict.discovered_at_ms(), 30);
    assert_eq!(
        conflict.resolve(RevisionId::new([5; 32]), 29),
        Err(DomainError::InvalidConflict)
    );
    conflict.resolve(RevisionId::new([5; 32]), 31).unwrap();
    assert!(format!("{:?}", conflict.state()).contains("Resolved"));
    assert!(format!("{:?}", MergeDecision::Conflict(conflict)).contains("Conflict"));

    let make_tombstone = |revision, deleted_at_ms| {
        ItemCandidate::new(
            RevisionId::new([revision; 32]),
            [],
            ItemState::Tombstone(Tombstone {
                item_id: ItemId::new([1; 16]),
                deleted_at_ms,
            }),
        )
        .unwrap()
    };
    let newer = make_tombstone(6, 50);
    let older = make_tombstone(7, 40);
    assert!(format!("{:?}", newer.state()).contains("Tombstone"));
    assert!(matches!(
        merge_candidates(
            &newer,
            &older,
            CausalRelation::Concurrent,
            RevisionId::new([8; 32]),
            ConflictId::new([9; 16]),
            60,
        )
        .unwrap(),
        MergeDecision::Selected(candidate) if candidate.revision_id() == newer.revision_id()
    ));
}

#[test]
fn redacted_view_kind_and_debug_cover_every_variant() {
    let records = [
        login("password"),
        AnyRecord::SecureNote(SecureNote {
            title: "note".into(),
            body: "body".into(),
        }),
        AnyRecord::Card(Card {
            title: "card".into(),
            holder: "Ada".into(),
            number: "4111111111111111".into(),
            expiry_month: 1,
            expiry_year: 2030,
            cvv: "123".into(),
            billing_zip: None,
        }),
        AnyRecord::TotpSeed(TotpSeed {
            label: "totp".into(),
            issuer: None,
            secret: vec![1],
            algorithm: "SHA1".into(),
            digits: 6,
            period: 30,
        }),
        AnyRecord::ApiKey(ApiKey {
            label: "api".into(),
            service: "service".into(),
            token: "token".into(),
            scopes: vec!["read".into()],
            expires_at: None,
        }),
        AnyRecord::DatabaseCredential(DatabaseCredential {
            label: "database".into(),
            engine: "postgres".into(),
            host: "localhost".into(),
            port: 5432,
            database: None,
            username: "ada".into(),
            password: "password".into(),
            lease_id: None,
            expires_at: None,
        }),
        AnyRecord::Opaque {
            content_type: "example/future/v1".into(),
            payload_bytes: vec![1, 2, 3],
        },
    ];
    let expected = [
        VaultRecordKind::Login,
        VaultRecordKind::SecureNote,
        VaultRecordKind::Card,
        VaultRecordKind::TotpSeed,
        VaultRecordKind::ApiKey,
        VaultRecordKind::DatabaseCredential,
        VaultRecordKind::Opaque,
    ];
    for (record, expected_kind) in records.iter().zip(expected) {
        let view = RedactedRecordView::from_record(record).unwrap();
        assert_eq!(view.kind(), expected_kind);
        assert!(
            format!("{view:?}").contains("redacted")
                || expected_kind == VaultRecordKind::Opaque
        );
    }
}

#[test]
fn errors_never_include_input_values() {
    for error in [
        DomainError::InvalidIdentifier,
        DomainError::InvalidContentType,
        DomainError::InvalidTimestamp,
        DomainError::InvalidTag,
        DomainError::BoundExceeded,
        DomainError::InvalidObservedSet,
        DomainError::SchemaMismatch,
        DomainError::IdentityMismatch,
        DomainError::InvalidConflict,
    ] {
        let display = error.to_string();
        assert!(display.starts_with("vault-pm-domain:"));
        assert!(!display.contains("needle"));
    }
}
