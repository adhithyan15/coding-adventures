use super::*;
use coding_adventures_canonical_cbor::encode;

fn sample_login() -> Login {
    Login {
        title: "GitHub".into(),
        username: "ada".into(),
        password: "p455w0rd".into(),
        urls: vec![
            "https://github.com".into(),
            "https://github.com/login".into(),
        ],
        notes: Some("personal account".into()),
    }
}

fn sample_card() -> Card {
    Card {
        title: "Personal Visa".into(),
        holder: "Ada Lovelace".into(),
        number: "4111111111111111".into(),
        expiry_month: 12,
        expiry_year: 2030,
        cvv: "123".into(),
        billing_zip: Some("OX1 4AR".into()),
    }
}

fn sample_totp() -> TotpSeed {
    TotpSeed {
        label: "GitHub: ada".into(),
        issuer: Some("GitHub".into()),
        secret: vec![0xDE, 0xAD, 0xBE, 0xEF, 0xCA, 0xFE, 0xBA, 0xBE, 0x12, 0x34],
        algorithm: "SHA1".into(),
        digits: 6,
        period: 30,
    }
}

fn sample_api_key() -> ApiKey {
    ApiKey {
        label: "ci-prod".into(),
        service: "github.com".into(),
        token: "ghp_abc1234567890def".into(),
        scopes: vec!["repo".into(), "workflow".into()],
        expires_at: Some(1_900_000_000),
    }
}

fn sample_db() -> DatabaseCredential {
    DatabaseCredential {
        label: "prod-postgres-readonly".into(),
        engine: "postgres".into(),
        host: "db.internal".into(),
        port: 5432,
        database: Some("warehouse".into()),
        username: "ro_xyz".into(),
        password: "ephemeral_ro_password".into(),
        lease_id: Some("lease/abc-123".into()),
        expires_at: Some(1_800_000_000),
    }
}

fn sample_note() -> SecureNote {
    SecureNote {
        title: "WiFi password".into(),
        body: "SSID: HomeNet\nKey: hunter2".into(),
    }
}

#[test]
fn record_debug_is_value_redacted() {
    let cases = [
        (format!("{:?}", sample_login()), "Login(<redacted>)"),
        (format!("{:?}", sample_note()), "SecureNote(<redacted>)"),
        (format!("{:?}", sample_card()), "Card(<redacted>)"),
        (format!("{:?}", sample_totp()), "TotpSeed(<redacted>)"),
        (format!("{:?}", sample_api_key()), "ApiKey(<redacted>)"),
        (
            format!("{:?}", sample_db()),
            "DatabaseCredential(<redacted>)",
        ),
    ];

    for (actual, expected) in cases {
        assert_eq!(actual, expected);
    }
    assert_eq!(format!("{:#?}", sample_login()), "Login(<redacted>)");
}

#[test]
fn any_record_debug_is_value_redacted() {
    let cases = [
        (
            AnyRecord::Login(sample_login()),
            "AnyRecord::Login(<redacted>)",
        ),
        (
            AnyRecord::SecureNote(sample_note()),
            "AnyRecord::SecureNote(<redacted>)",
        ),
        (
            AnyRecord::Card(sample_card()),
            "AnyRecord::Card(<redacted>)",
        ),
        (
            AnyRecord::TotpSeed(sample_totp()),
            "AnyRecord::TotpSeed(<redacted>)",
        ),
        (
            AnyRecord::ApiKey(sample_api_key()),
            "AnyRecord::ApiKey(<redacted>)",
        ),
        (
            AnyRecord::DatabaseCredential(sample_db()),
            "AnyRecord::DatabaseCredential(<redacted>)",
        ),
        (
            AnyRecord::Opaque {
                content_type: "vault/private-token/v1".into(),
                payload_bytes: b"raw opaque secret".to_vec(),
            },
            "AnyRecord::Opaque(<redacted>)",
        ),
    ];

    for (record, expected) in cases {
        assert_eq!(format!("{record:?}"), expected);
        assert_eq!(format!("{record:#?}"), expected);
    }
}

// --- Per-type round-trips ---

#[test]
fn login_roundtrip() {
    let r = sample_login();
    let bytes = encode_record(&r).unwrap();
    let back = decode_record_as::<Login>(&bytes).unwrap();
    assert_eq!(back, r);
}

#[test]
fn note_roundtrip() {
    let r = sample_note();
    let bytes = encode_record(&r).unwrap();
    let back = decode_record_as::<SecureNote>(&bytes).unwrap();
    assert_eq!(back, r);
}

#[test]
fn card_roundtrip() {
    let r = sample_card();
    let bytes = encode_record(&r).unwrap();
    let back = decode_record_as::<Card>(&bytes).unwrap();
    assert_eq!(back, r);
}

#[test]
fn totp_roundtrip() {
    let r = sample_totp();
    let bytes = encode_record(&r).unwrap();
    let back = decode_record_as::<TotpSeed>(&bytes).unwrap();
    assert_eq!(back, r);
}

#[test]
fn api_key_roundtrip() {
    let r = sample_api_key();
    let bytes = encode_record(&r).unwrap();
    let back = decode_record_as::<ApiKey>(&bytes).unwrap();
    assert_eq!(back, r);
}

#[test]
fn db_credential_roundtrip() {
    let r = sample_db();
    let bytes = encode_record(&r).unwrap();
    let back = decode_record_as::<DatabaseCredential>(&bytes).unwrap();
    assert_eq!(back, r);
}

// --- AnyRecord dispatch ---

#[test]
fn any_record_dispatches_login() {
    let r = sample_login();
    let bytes = encode_record(&r).unwrap();
    let any = decode_record(&bytes).unwrap();
    match any {
        AnyRecord::Login(l) => assert_eq!(l, r),
        _ => panic!("expected AnyRecord::Login"),
    }
}

#[test]
fn any_record_dispatches_db_credential() {
    let r = sample_db();
    let bytes = encode_record(&r).unwrap();
    let any = decode_record(&bytes).unwrap();
    match any {
        AnyRecord::DatabaseCredential(d) => assert_eq!(d, r),
        _ => panic!("expected AnyRecord::DatabaseCredential"),
    }
}

#[test]
fn any_record_summary_counts_login_shape_without_values() {
    let r = sample_login();
    let bytes = encode_record(&r).unwrap();
    let any = decode_record(&bytes).unwrap();
    let summary = any.summary();

    assert_eq!(any.kind(), VaultRecordKind::Login);
    assert_eq!(VaultRecordKind::Login.content_type(), Some(LOGIN_V1));
    assert_eq!(
        summary,
        VaultRecordSummary {
            kind: VaultRecordKind::Login,
            secret_field_count: 1,
            optional_field_count: 1,
            list_item_count: 2,
            has_expiry: false,
            has_lease: false,
            opaque_content_type_len: 0,
            opaque_payload_bytes: 0,
        }
    );
    assert!(summary.is_first_party());
    assert!(summary.is_password_manager_record());
    assert!(!summary.is_machine_secret_record());
    assert!(summary.carries_sensitive_fields());

    let debug = format!("{summary:?}");
    assert!(!debug.contains("p455w0rd"));
    assert!(!debug.contains("GitHub"));
    assert!(!debug.contains("personal account"));
}

#[test]
fn any_record_summary_marks_machine_secret_lease_and_expiry() {
    let r = sample_db();
    let bytes = encode_record(&r).unwrap();
    let any = decode_record(&bytes).unwrap();
    let summary = any.summary();

    assert_eq!(
        summary,
        VaultRecordSummary {
            kind: VaultRecordKind::DatabaseCredential,
            secret_field_count: 1,
            optional_field_count: 3,
            list_item_count: 0,
            has_expiry: true,
            has_lease: true,
            opaque_content_type_len: 0,
            opaque_payload_bytes: 0,
        }
    );
    assert!(summary.is_first_party());
    assert!(!summary.is_password_manager_record());
    assert!(summary.is_machine_secret_record());
    assert!(summary.carries_sensitive_fields());

    let debug = format!("{summary:?}");
    assert!(!debug.contains("ephemeral_ro_password"));
    assert!(!debug.contains("lease/abc-123"));
    assert!(!debug.contains("db.internal"));
}

// --- Canonical idempotence ---

#[test]
fn encode_is_byte_stable_across_struct_orderings() {
    // Build "the same login" twice — the struct is the same so
    // canonical-CBOR must produce identical bytes.
    let bytes_a = encode_record(&sample_login()).unwrap();
    let bytes_b = encode_record(&sample_login()).unwrap();
    assert_eq!(bytes_a, bytes_b);
}

#[test]
fn decode_then_reencode_is_byte_stable() {
    let bytes = encode_record(&sample_card()).unwrap();
    let any = decode_record(&bytes).unwrap();
    let card = match any {
        AnyRecord::Card(c) => c,
        _ => unreachable!(),
    };
    let bytes2 = encode_record(&card).unwrap();
    assert_eq!(bytes, bytes2);
}

// --- Content-type rejection ---

#[test]
fn decode_record_as_rejects_wrong_content_type() {
    let bytes = encode_record(&sample_login()).unwrap();
    let err = decode_record_as::<SecureNote>(&bytes).unwrap_err();
    match err {
        VaultRecordError::ContentTypeMismatch { expected, actual } => {
            assert_eq!(expected, SECURE_NOTE_V1);
            assert_eq!(actual, LOGIN_V1);
        }
        other => panic!("expected ContentTypeMismatch, got {:?}", other),
    }
}

// --- Unknown content type → opaque pass-through ---

#[test]
fn unknown_content_type_decodes_as_opaque() {
    // Hand-build a record with an unknown content type.
    let envelope = CborValue::Map(vec![
        (
            CborValue::text("t"),
            CborValue::text("vault/biometric-prf-blob/v1".to_string()),
        ),
        (
            CborValue::text("d"),
            CborValue::Map(vec![(
                CborValue::text("hash"),
                CborValue::Bytes(vec![1, 2, 3, 4]),
            )]),
        ),
    ]);
    let bytes = encode(&envelope);

    let any = decode_record(&bytes).unwrap();
    match any {
        AnyRecord::Opaque {
            content_type,
            payload_bytes,
        } => {
            assert_eq!(content_type, "vault/biometric-prf-blob/v1");
            // payload_bytes is the canonical CBOR of {"hash":h'01020304'}.
            let payload = decode(&payload_bytes).unwrap();
            if let CborValue::Map(m) = payload {
                assert_eq!(m.len(), 1);
            } else {
                panic!("expected map");
            }
        }
        other => panic!("expected Opaque, got {:?}", other),
    }
}

#[test]
fn opaque_summary_preserves_only_lengths() {
    let envelope = CborValue::Map(vec![
        (
            CborValue::text("t"),
            CborValue::text("vault/custom-secret/v9".to_string()),
        ),
        (
            CborValue::text("d"),
            CborValue::Map(vec![(
                CborValue::text("token"),
                CborValue::Bytes(vec![9, 8, 7]),
            )]),
        ),
    ]);
    let any = decode_record(&encode(&envelope)).unwrap();
    let summary = any.summary();

    let payload_bytes = match any {
        AnyRecord::Opaque { payload_bytes, .. } => payload_bytes,
        _ => unreachable!(),
    };
    assert_eq!(
        summary,
        VaultRecordSummary {
            kind: VaultRecordKind::Opaque,
            secret_field_count: 0,
            optional_field_count: 0,
            list_item_count: 0,
            has_expiry: false,
            has_lease: false,
            opaque_content_type_len: "vault/custom-secret/v9".len(),
            opaque_payload_bytes: payload_bytes.len(),
        }
    );
    assert!(!summary.is_first_party());
    assert!(summary.is_opaque());
    assert_eq!(VaultRecordKind::Opaque.content_type(), None);

    let debug = format!("{summary:?}");
    assert!(!debug.contains("vault/custom-secret/v9"));
    assert!(!debug.contains("token"));
}

#[test]
fn opaque_roundtrip_via_encode_opaque() {
    let envelope = CborValue::Map(vec![
        (
            CborValue::text("t"),
            CborValue::text("vault/custom-app/v1".to_string()),
        ),
        (
            CborValue::text("d"),
            CborValue::Map(vec![
                (CborValue::text("k1"), CborValue::Unsigned(42)),
                (CborValue::text("k2"), CborValue::text("hello".to_string())),
            ]),
        ),
    ]);
    let bytes = encode(&envelope);
    let any = decode_record(&bytes).unwrap();
    let (ct, payload) = match any {
        AnyRecord::Opaque {
            content_type,
            payload_bytes,
        } => (content_type, payload_bytes),
        _ => unreachable!(),
    };
    let bytes2 = encode_opaque(&ct, &payload).unwrap();
    assert_eq!(bytes, bytes2);
}

#[test]
fn encode_opaque_reports_an_undepictable_payload_instead_of_panicking() {
    use coding_adventures_canonical_cbor::MAX_DECODE_DEPTH;

    // `0x81` is a one-element array header, so a run of them is a chain of
    // singleton arrays around the final `0x00`. A chain exactly as deep as
    // the decoder allows still decodes on its own, but the envelope adds
    // one more level, which the encoder does not allow.
    let mut deepest_decodable = vec![0x81_u8; MAX_DECODE_DEPTH];
    deepest_decodable.push(0x00);
    assert!(decode(&deepest_decodable).is_ok());
    assert!(matches!(
        encode_opaque("vault/custom-app/v1", &deepest_decodable),
        Err(VaultRecordError::Cbor(CborError::EncodeTooDeep))
    ));

    // One level shallower leaves exactly enough room for the envelope, so
    // the boundary is proven from both sides.
    let mut deepest_wrappable = vec![0x81_u8; MAX_DECODE_DEPTH - 1];
    deepest_wrappable.push(0x00);
    assert!(encode_opaque("vault/custom-app/v1", &deepest_wrappable).is_ok());
}

/// The wire bytes a peer with a larger framing budget writes for one
/// opaque record holding a byte string of `payload_len` bytes.
///
/// Built directly rather than through `encode_opaque`, because past
/// 1 MiB this product's own encoder will not write them. Canonical map
/// order puts the equal-length key "d" before "t".
fn peer_authored_opaque_wire(payload_len: usize) -> Vec<u8> {
    // Smallest-form length header for a byte string, the same choice
    // the canonical encoder makes -- a longer form would be rejected
    // by the decoder before any of this mattered.
    let header = match payload_len as u64 {
        0..=23 => vec![0x40 | payload_len as u8],
        24..=0xFF => vec![0x58, payload_len as u8],
        0x100..=0xFFFF => {
            let mut header = vec![0x59];
            header.extend_from_slice(&(payload_len as u16).to_be_bytes());
            header
        }
        _ => {
            let mut header = vec![0x5a];
            header.extend_from_slice(&(payload_len as u32).to_be_bytes());
            header
        }
    };
    let mut wire = vec![0xa2, 0x61, b'd'];
    wire.extend_from_slice(&header);
    wire.extend(std::iter::repeat_n(0x5a_u8, payload_len));
    wire.extend_from_slice(&[0x61, b't', 0x73]);
    wire.extend_from_slice(b"vault/custom-app/v1");
    wire
}

#[test]
fn an_opaque_payload_too_large_to_re_encode_still_decodes() {
    use coding_adventures_canonical_cbor::MAX_ENCODED_SIZE;

    // The record class that used to deny the whole vault. A caller's
    // framing bound need not match the encoder's, so a record can
    // arrive that decodes and that the encoder would refuse to re-emit.
    // Because this decode runs during vault open, refusing it is not a
    // survivable failure -- so the arm must not re-encode at all.
    let wire = peer_authored_opaque_wire(MAX_ENCODED_SIZE);
    assert!(decode(&wire).is_ok(), "the peer's record must decode");

    let AnyRecord::Opaque {
        content_type,
        payload_bytes,
    } = decode_record(&wire).unwrap()
    else {
        panic!("an unknown content type must decode as opaque")
    };
    assert_eq!(content_type, "vault/custom-app/v1");
    // The payload is exactly the sub-slice from the wire: the four-byte
    // header plus the body, and nothing of the envelope around it.
    assert_eq!(payload_bytes.len(), MAX_ENCODED_SIZE + 5);
    assert_eq!(payload_bytes.as_slice(), &wire[3..wire.len() - 22]);

    // Writing it back is still refused, which is the correct place for
    // the ceiling: it costs one record rather than the vault.
    assert!(matches!(
        encode_opaque(&content_type, &payload_bytes),
        Err(VaultRecordError::Cbor(CborError::EncodeTooLarge))
    ));
}

#[test]
fn opaque_payload_bytes_are_what_re_encoding_would_have_produced() {
    // Slicing replaced a re-encode, so the two have to agree wherever
    // the re-encode was possible at all. This is the property
    // `encode_opaque` round trips on, and the one the application's
    // authored opaque merge checks its input against.
    for payload_len in [0, 1, 23, 24, 255, 256, 65_535, 65_536] {
        let wire = peer_authored_opaque_wire(payload_len);
        let AnyRecord::Opaque { payload_bytes, .. } = decode_record(&wire).unwrap() else {
            panic!("an unknown content type must decode as opaque")
        };
        let payload = decode(&payload_bytes).unwrap();
        assert_eq!(
            payload_bytes,
            try_encode(&payload).unwrap(),
            "sliced and re-encoded payloads must agree at length {payload_len}",
        );
        assert_eq!(
            encode_opaque("vault/custom-app/v1", &payload_bytes).unwrap(),
            wire,
            "the record must round trip to the same wire bytes at length {payload_len}",
        );
    }
}

#[test]
fn opaque_payload_bytes_are_sliced_for_every_payload_shape() {
    // The span the decoder reports has to be right for every value
    // shape, not just the byte strings a large payload happens to use:
    // an off-by-one would silently store a different payload.
    for payload in [
        CborValue::Unsigned(0),
        CborValue::Unsigned(u64::MAX),
        CborValue::Negative(41),
        CborValue::Bytes(Vec::new()),
        CborValue::text("text"),
        CborValue::Array(vec![CborValue::Null, CborValue::Bool(true)]),
        CborValue::Map(vec![(CborValue::text("k"), CborValue::Unsigned(1))]),
        CborValue::Tag(7, Box::new(CborValue::text("tagged"))),
        CborValue::Null,
    ] {
        let expected = try_encode(&payload).unwrap();
        let wire = encode_opaque("vault/custom-app/v1", &expected).unwrap();
        let AnyRecord::Opaque { payload_bytes, .. } = decode_record(&wire).unwrap() else {
            panic!("an unknown content type must decode as opaque")
        };
        assert_eq!(
            payload_bytes, expected,
            "payload {payload:?} must slice out"
        );
    }
}

/// A `Login` whose password is `n` bytes long and whose every other
/// field is as short as the schema permits, so the encoded length is
/// `n` plus a constant.
fn login_with_password_len(n: usize) -> Login {
    Login {
        title: String::new(),
        username: String::new(),
        password: "a".repeat(n),
        urls: Vec::new(),
        notes: None,
    }
}

#[test]
fn encode_record_reports_an_oversized_record_instead_of_panicking() {
    use coding_adventures_canonical_cbor::MAX_ENCODED_SIZE;

    // The boundary is derived, not guessed, so it stays exact if the
    // schema or the ceiling ever moves.
    //
    // CBOR text headers are length-prefixed, and the prefix widens in
    // steps: 1 byte below 24, then 2, 3, 5, 9. Measuring the constant
    // overhead at a password length that is already in the same
    // 5-byte-header bracket as `MAX_ENCODED_SIZE` (anything in
    // 65_536 ..= 4_294_967_295) means the constant really is constant
    // across the arithmetic below.
    const PROBE: usize = 65_536;
    let probe_len = encode_record(&login_with_password_len(PROBE))
        .expect("the probe is far below the ceiling")
        .len();
    let overhead = probe_len - PROBE;

    // Exactly at the ceiling: accepted, and it really is exact.
    let largest = MAX_ENCODED_SIZE - overhead;
    let at_ceiling = encode_record(&login_with_password_len(largest))
        .expect("a record encoding to exactly MAX_ENCODED_SIZE is legal");
    assert_eq!(at_ceiling.len(), MAX_ENCODED_SIZE);

    // One single byte more: refused, and refused *without panicking*,
    // which is the whole point. This is the record a peer device with
    // a 16 MiB plaintext budget can legally author and sync to us.
    assert!(matches!(
        encode_record(&login_with_password_len(largest + 1)),
        Err(VaultRecordError::Cbor(CborError::EncodeTooLarge))
    ));

    // And far past it, the way a real poisoned record looks: 2 MiB is
    // comfortably inside vault-pm's 16 MiB plaintext gate and
    // comfortably outside the encoder's 1 MiB one.
    assert!(matches!(
        encode_record(&login_with_password_len(2 * 1024 * 1024)),
        Err(VaultRecordError::Cbor(CborError::EncodeTooLarge))
    ));
}

#[test]
fn every_first_party_record_type_reports_oversize() {
    // The `Result` sits on the generic entry point rather than inside
    // any one schema, so the guarantee has to hold for all six. Each
    // record below is built from the crate's own sample and then has a
    // single 2 MiB field substituted, which is the shape a peer record
    // between the two ceilings actually takes.
    let huge = "a".repeat(2 * 1024 * 1024);
    let too_large = |result: Result<Vec<u8>, VaultRecordError>| {
        matches!(
            result,
            Err(VaultRecordError::Cbor(CborError::EncodeTooLarge))
        )
    };

    let mut login = sample_login();
    login.password = huge.clone();
    assert!(too_large(encode_record(&login)));

    let mut note = sample_note();
    note.body = huge.clone();
    assert!(too_large(encode_record(&note)));

    let mut card = sample_card();
    card.number = huge.clone();
    assert!(too_large(encode_record(&card)));

    let mut totp = sample_totp();
    // The TOTP seed is raw bytes rather than text, so the same
    // oversize arrives through a different CBOR major type.
    totp.secret = huge.clone().into_bytes();
    assert!(too_large(encode_record(&totp)));

    let mut api_key = sample_api_key();
    api_key.token = huge.clone();
    assert!(too_large(encode_record(&api_key)));

    let mut db = sample_db();
    db.password = huge;
    assert!(too_large(encode_record(&db)));
}

// --- Schema mismatch rejection ---

#[test]
fn login_missing_password_is_schema_mismatch() {
    // Hand-build a login record with no password field.
    let envelope = CborValue::Map(vec![
        (CborValue::text("t"), CborValue::text(LOGIN_V1.to_string())),
        (
            CborValue::text("d"),
            CborValue::Map(vec![
                (CborValue::text("title"), CborValue::text("x".to_string())),
                (
                    CborValue::text("username"),
                    CborValue::text("y".to_string()),
                ),
                (CborValue::text("urls"), CborValue::Array(vec![])),
            ]),
        ),
    ]);
    let bytes = encode(&envelope);
    let err = decode_record_as::<Login>(&bytes).unwrap_err();
    assert!(matches!(err, VaultRecordError::SchemaMismatch { .. }));
}

#[test]
fn card_with_invalid_month_is_schema_mismatch() {
    let mut c = sample_card();
    c.expiry_month = 13;
    let bytes = encode_record(&c).unwrap();
    let err = decode_record_as::<Card>(&bytes).unwrap_err();
    match err {
        VaultRecordError::SchemaMismatch { what } => {
            assert!(what.contains("month"));
        }
        other => panic!("expected SchemaMismatch, got {:?}", other),
    }
}

#[test]
fn totp_with_invalid_digits_is_schema_mismatch() {
    let mut t = sample_totp();
    t.digits = 100;
    let bytes = encode_record(&t).unwrap();
    let err = decode_record_as::<TotpSeed>(&bytes).unwrap_err();
    assert!(matches!(err, VaultRecordError::SchemaMismatch { .. }));
}

// --- Schema mismatch through `decode_record` is quarantined, not denied ---
//
// The three tests above prove `decode_record_as::<T>` — a caller asking
// for one specific type — still fails closed on schema mismatch. These
// prove `decode_record` — the general decoder `decode_live` in the
// application layer calls at vault-open time — does not: it must
// materialise something rather than propagate the error, because
// propagating it here is exactly the bug this quarantine variant
// exists to close (see the `decode_record` doc comment).

#[test]
fn login_missing_password_via_decode_record_is_quarantined_not_denied() {
    // Same malformed bytes as `login_missing_password_is_schema_mismatch`,
    // but through the general decoder instead of the type-specific one.
    let envelope = CborValue::Map(vec![
        (CborValue::text("t"), CborValue::text(LOGIN_V1.to_string())),
        (
            CborValue::text("d"),
            CborValue::Map(vec![
                (CborValue::text("title"), CborValue::text("x".to_string())),
                (
                    CborValue::text("username"),
                    CborValue::text("y".to_string()),
                ),
                (CborValue::text("urls"), CborValue::Array(vec![])),
            ]),
        ),
    ]);
    let bytes = encode(&envelope);

    let any = decode_record(&bytes).expect(
        "a schema-mismatched but well-formed-envelope record must still decode \
         (as Quarantined), never deny the whole decode",
    );
    match any {
        AnyRecord::Quarantined {
            content_type,
            payload_bytes,
            reason,
        } => {
            assert_eq!(content_type, LOGIN_V1);
            assert!(reason.contains("password"));
            // The quarantined bytes are exactly the inner "d" payload's
            // own canonical CBOR — the same slice-not-re-encode contract
            // the Opaque arm already gives.
            let payload = decode(&payload_bytes).unwrap();
            if let CborValue::Map(entries) = payload {
                assert_eq!(entries.len(), 3);
            } else {
                panic!("expected map");
            }
        }
        other => panic!("expected Quarantined, got {:?}", other),
    }
}

#[test]
fn card_with_invalid_month_via_decode_record_is_quarantined() {
    let mut c = sample_card();
    c.expiry_month = 13;
    let bytes = encode_record(&c).unwrap();
    let any = decode_record(&bytes).unwrap();
    match any {
        AnyRecord::Quarantined {
            content_type,
            reason,
            ..
        } => {
            assert_eq!(content_type, CARD_V1);
            assert!(reason.contains("month"));
        }
        other => panic!("expected Quarantined, got {:?}", other),
    }
}

#[test]
fn quarantined_record_kind_and_summary_are_distinct_from_opaque() {
    let mut t = sample_totp();
    t.digits = 100;
    let bytes = encode_record(&t).unwrap();
    let any = decode_record(&bytes).unwrap();

    assert_eq!(any.kind(), VaultRecordKind::Quarantined);
    assert_ne!(any.kind(), VaultRecordKind::Opaque);
    assert!(!any.kind().is_first_party());

    let summary = any.summary();
    assert_eq!(summary.kind, VaultRecordKind::Quarantined);
    assert!(summary.is_quarantined());
    assert!(!summary.is_opaque());
    assert!(!summary.is_first_party());
    assert_eq!(summary.opaque_content_type_len, TOTP_SEED_V1.len());
    assert!(summary.opaque_payload_bytes > 0);
}

#[test]
fn quarantined_record_debug_is_value_redacted() {
    let mut c = sample_card();
    c.expiry_month = 13;
    let bytes = encode_record(&c).unwrap();
    let any = decode_record(&bytes).unwrap();
    assert_eq!(format!("{any:?}"), "AnyRecord::Quarantined(<redacted>)");
}

#[test]
fn a_malformed_envelope_still_denies_decode_record_entirely() {
    // Quarantine only widens the *schema-mismatch* case. A record whose
    // envelope itself is broken (not a {t,d} map, "t" the wrong type,
    // etc.) is not something any content type can be attributed to, and
    // must still fail outright rather than being silently accepted as
    // some fabricated quarantine record.
    let not_a_record = encode(&CborValue::Array(vec![CborValue::Unsigned(1)]));
    assert!(matches!(
        decode_record(&not_a_record),
        Err(VaultRecordError::NotARecord)
    ));

    let bad_envelope = CborValue::Map(vec![
        (CborValue::text("t"), CborValue::Unsigned(1)),
        (CborValue::text("d"), CborValue::Map(vec![])),
    ]);
    assert!(matches!(
        decode_record(&encode(&bad_envelope)),
        Err(VaultRecordError::BadEnvelope)
    ));
}

// --- Envelope rejection ---

#[test]
fn decode_rejects_top_level_array() {
    let bytes = encode(&CborValue::Array(vec![CborValue::Unsigned(1)]));
    let err = decode_record(&bytes).unwrap_err();
    assert!(matches!(err, VaultRecordError::NotARecord));
}

#[test]
fn decode_rejects_envelope_with_extra_field() {
    let envelope = CborValue::Map(vec![
        (CborValue::text("t"), CborValue::text(LOGIN_V1.to_string())),
        (CborValue::text("d"), CborValue::Map(vec![])),
        (CborValue::text("x"), CborValue::Unsigned(42)),
    ]);
    let bytes = encode(&envelope);
    let err = decode_record(&bytes).unwrap_err();
    assert!(matches!(err, VaultRecordError::NotARecord));
}

#[test]
fn decode_rejects_a_two_entry_map_whose_keys_are_not_t_and_d() {
    // Two entries is the right *count*, so this reaches the key match
    // rather than the arity check -- the one branch of the shared
    // envelope routine that neither arity nor value-type tests cover.
    let envelope = CborValue::Map(vec![
        (CborValue::text("a"), CborValue::text(LOGIN_V1.to_string())),
        (CborValue::text("b"), CborValue::Map(vec![])),
    ]);
    let bytes = encode(&envelope);
    assert!(matches!(
        decode_record(&bytes).unwrap_err(),
        VaultRecordError::BadEnvelope
    ));
    assert!(matches!(
        decode_record_as::<Login>(&bytes).unwrap_err(),
        VaultRecordError::BadEnvelope
    ));
}

#[test]
fn decode_rejects_envelope_with_t_not_text() {
    let envelope = CborValue::Map(vec![
        (CborValue::text("t"), CborValue::Unsigned(1)),
        (CborValue::text("d"), CborValue::Map(vec![])),
    ]);
    let bytes = encode(&envelope);
    let err = decode_record(&bytes).unwrap_err();
    assert!(matches!(err, VaultRecordError::BadEnvelope));
}

// --- Forward compatibility: extra unknown fields are tolerated ---

#[test]
fn extra_unknown_fields_in_payload_are_ignored() {
    // Take a Login and inject an extra field "future_field".
    // (Build the CBOR manually to bypass encode_payload.)
    let envelope = CborValue::Map(vec![
        (CborValue::text("t"), CborValue::text(LOGIN_V1.to_string())),
        (
            CborValue::text("d"),
            CborValue::Map(vec![
                (CborValue::text("title"), CborValue::text("x".to_string())),
                (
                    CborValue::text("username"),
                    CborValue::text("y".to_string()),
                ),
                (
                    CborValue::text("password"),
                    CborValue::text("z".to_string()),
                ),
                (CborValue::text("urls"), CborValue::Array(vec![])),
                (
                    CborValue::text("future_field"),
                    CborValue::Bytes(vec![0xAA, 0xBB]),
                ),
            ]),
        ),
    ]);
    let bytes = encode(&envelope);
    let any = decode_record(&bytes).unwrap();
    match any {
        AnyRecord::Login(_) => {} // succeeded
        other => panic!("expected Login, got {:?}", other),
    }
}

// --- Display strings come from literals only ---

#[test]
fn error_display_strings_are_static() {
    let errs: Vec<VaultRecordError> = vec![
        VaultRecordError::Cbor(CborError::UnexpectedEof),
        VaultRecordError::NotARecord,
        VaultRecordError::BadEnvelope,
        VaultRecordError::ContentTypeMismatch {
            expected: "vault/login/v1",
            actual: "ATTACKER\u{0}\u{1}\u{2}".into(),
        },
        VaultRecordError::SchemaMismatch { what: "x" },
    ];
    for e in &errs {
        let s = e.to_string();
        assert!(s.starts_with("vault-records:"));
        // The Display for ContentTypeMismatch must NOT include
        // the attacker-controlled `actual` value.
        if let VaultRecordError::ContentTypeMismatch { .. } = e {
            assert!(!s.contains("ATTACKER"));
        }
    }
}

#[test]
fn error_debug_strings_are_static() {
    let cases = [
        (
            VaultRecordError::Cbor(CborError::UnexpectedEof),
            "VaultRecordError::Cbor",
        ),
        (VaultRecordError::NotARecord, "VaultRecordError::NotARecord"),
        (
            VaultRecordError::BadEnvelope,
            "VaultRecordError::BadEnvelope",
        ),
        (
            VaultRecordError::ContentTypeMismatch {
                expected: LOGIN_V1,
                actual: "ATTACKER-CONTROLLED-CONTENT-TYPE".into(),
            },
            "VaultRecordError::ContentTypeMismatch",
        ),
        (
            VaultRecordError::SchemaMismatch {
                what: "static schema detail",
            },
            "VaultRecordError::SchemaMismatch",
        ),
    ];

    for (error, expected) in cases {
        assert_eq!(format!("{error:?}"), expected);
        assert_eq!(format!("{error:#?}"), expected);
    }
}

// --- CborValue zeroization (item #9) ---

/// Every leaf of a `CborValue` tree, no matter how deeply nested
/// under `Array`/`Map`/`Tag`, is empty after `zeroize_cbor_value`.
/// The checker below has its own exhaustive match (no wildcard),
/// so this test is a second, independent enforcement point beyond
/// `zeroize_cbor_value`'s own: if canonical-cbor ever grows a new
/// variant, *this* match fails to compile too, not just the one in
/// the production code it's checking.
#[test]
fn zeroize_cbor_value_wipes_every_variant() {
    fn assert_no_plaintext_remains(v: &CborValue) {
        match v {
            CborValue::Text(s) => assert!(s.is_empty(), "unwiped Text leaf: {s:?}"),
            CborValue::Bytes(b) => assert!(b.is_empty(), "unwiped Bytes leaf: {b:?}"),
            CborValue::Array(items) => items.iter().for_each(assert_no_plaintext_remains),
            CborValue::Map(entries) => entries.iter().for_each(|(k, v)| {
                assert_no_plaintext_remains(k);
                assert_no_plaintext_remains(v);
            }),
            CborValue::Tag(_, inner) => assert_no_plaintext_remains(inner),
            CborValue::Unsigned(_)
            | CborValue::Negative(_)
            | CborValue::Bool(_)
            | CborValue::Null => {}
        }
    }

    let mut value = CborValue::Map(vec![
        (
            CborValue::text("password"),
            CborValue::text("hunter2-super-secret"),
        ),
        (
            CborValue::text("totp-seed"),
            CborValue::bytes(vec![0xDE, 0xAD, 0xBE, 0xEF]),
        ),
        (
            CborValue::text("nested"),
            CborValue::Array(vec![
                CborValue::text("nested-secret-one"),
                CborValue::bytes(b"nested-secret-two".to_vec()),
                CborValue::Tag(
                    61,
                    Box::new(CborValue::Map(vec![(
                        CborValue::text("k"),
                        CborValue::text("tagged-and-mapped-secret"),
                    )])),
                ),
            ]),
        ),
        (CborValue::text("count"), CborValue::Unsigned(42)),
        (CborValue::text("delta"), CborValue::Negative(7)),
        (CborValue::text("flag"), CborValue::Bool(true)),
        (CborValue::text("absent"), CborValue::Null),
    ]);

    zeroize_cbor_value(&mut value);

    // The map's own keys are plaintext field names, not secrets —
    // but they went through the same recursive walk as everything
    // else, so confirming they're wiped too proves the walk really
    // is unconditional rather than special-casing "looks secret."
    assert_no_plaintext_remains(&value);
}

#[test]
fn zeroize_cbor_value_on_scalars_is_a_harmless_no_op() {
    for mut v in [
        CborValue::Unsigned(9),
        CborValue::Negative(3),
        CborValue::Bool(false),
        CborValue::Null,
    ] {
        let before = v.clone();
        zeroize_cbor_value(&mut v);
        assert_eq!(v, before);
    }
}

#[test]
fn secret_cbor_value_derefs_for_read_access_before_drop() {
    let secret = SecretCborValue::new(CborValue::Map(vec![(
        CborValue::text("password"),
        CborValue::text("still-readable"),
    )]));
    // `expect_map`/`try_encode`/`VaultRecord::decode_payload` all
    // take `&CborValue`; this is the coercion `encode_record`,
    // `encode_opaque`, and every typed decode rely on.
    let entries = expect_map(&secret).unwrap();
    assert_eq!(get_text(entries, "password").unwrap(), "still-readable");
}

/// Proves `SecretCborValue::drop` actually runs the wipe — on the
/// ordinary success path, on early return, *and* on panic unwind —
/// without reading through a pointer into memory the real `Drop`
/// has already deallocated (unsound, and this crate forbids
/// `unsafe` outright). Instead this observes the one side effect
/// `Drop::drop` produces that's safe to check after the fact: the
/// `#[cfg(test)]` counter it increments. `SECRET_CBOR_VALUE_DROPS`
/// is a single process-wide counter shared with every other test
/// that (directly or via `encode_record`/`decode_record`) drops a
/// `SecretCborValue` concurrently, so this only ever asserts the
/// counter moved *forward*, never an exact value — the one
/// assertion that stays true no matter what else is running.
#[test]
fn secret_cbor_value_drop_runs_even_on_panic_unwind() {
    use core::sync::atomic::Ordering;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    // Ordinary scope exit.
    let before = SECRET_CBOR_VALUE_DROPS.load(Ordering::Relaxed);
    {
        let _secret = SecretCborValue::new(CborValue::text("wiped-on-scope-exit"));
    }
    assert!(
        SECRET_CBOR_VALUE_DROPS.load(Ordering::Relaxed) > before,
        "SecretCborValue::drop did not run on ordinary scope exit"
    );

    // Panic unwind mid-operation, the case the rejected
    // error-path-only quick fix (see the section 2a comment above
    // `zeroize_cbor_value`) would not have covered.
    let before = SECRET_CBOR_VALUE_DROPS.load(Ordering::Relaxed);
    let result = catch_unwind(AssertUnwindSafe(|| {
        let _secret = SecretCborValue::new(CborValue::text("wiped-on-panic-unwind"));
        panic!("simulated mid-operation failure");
    }));
    assert!(result.is_err(), "panic did not propagate");
    assert!(
        SECRET_CBOR_VALUE_DROPS.load(Ordering::Relaxed) > before,
        "SecretCborValue::drop did not run during unwind"
    );
}

/// End-to-end: `encode_record` and `decode_record` each build
/// exactly one caller-side `SecretCborValue` around real record
/// plaintext, and each one drops (wiping it) by the time the
/// function returns.
#[test]
fn encode_and_decode_record_each_wipe_their_own_cbor_tree() {
    use core::sync::atomic::Ordering;

    let login = sample_login();

    let before = SECRET_CBOR_VALUE_DROPS.load(Ordering::Relaxed);
    let bytes = encode_record(&login).unwrap();
    assert!(
        SECRET_CBOR_VALUE_DROPS.load(Ordering::Relaxed) > before,
        "encode_record did not wipe its envelope"
    );

    let before = SECRET_CBOR_VALUE_DROPS.load(Ordering::Relaxed);
    let decoded = decode_record(&bytes).unwrap();
    assert!(
        SECRET_CBOR_VALUE_DROPS.load(Ordering::Relaxed) > before,
        "decode_record did not wipe its payload"
    );
    assert!(matches!(decoded, AnyRecord::Login(_)));
}

/// Pins a security-review finding against an earlier version of
/// `split_envelope`: its loop used to `return Err(...)` the moment it
/// saw a rejected entry, which abandoned `entries`' iterator mid-walk.
/// Canonical key order sorts `"a"` before `"d"` (equal encoded length,
/// `"a"` < `"d"` bytewise), so a malformed envelope shaped `{"a": …,
/// "d": <secret>}` reached the unrecognised `"a"` key first and
/// returned before the loop ever visited the legitimate `"d"` entry —
/// which still held real secret plaintext. That entry was never
/// wrapped in `SecretCborValue` at all, so it dropped through
/// ordinary, non-wiping `Drop` on the way out, unwiped. The loop no
/// longer returns early (see its doc comment); this proves the `"d"`
/// entry gets wrapped and wiped regardless of what its sibling looked
/// like or which one the loop reached first.
#[test]
fn a_malformed_envelopes_second_entry_is_still_wiped_even_when_the_first_is_rejected() {
    use core::sync::atomic::Ordering;

    let envelope = CborValue::Map(vec![
        (CborValue::text("a"), CborValue::Null),
        (
            CborValue::text("d"),
            CborValue::text("a-secret-that-must-still-be-wiped"),
        ),
    ]);
    let bytes = encode(&envelope);

    let before = SECRET_CBOR_VALUE_DROPS.load(Ordering::Relaxed);
    assert!(matches!(
        decode_record(&bytes).unwrap_err(),
        VaultRecordError::BadEnvelope
    ));
    assert!(
        SECRET_CBOR_VALUE_DROPS.load(Ordering::Relaxed) > before,
        "the legitimate \"d\" entry, arriving after a rejected sibling, was never \
         wrapped in SecretCborValue and so was never wiped"
    );
}
