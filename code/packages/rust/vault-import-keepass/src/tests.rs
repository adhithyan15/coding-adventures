use super::test_support::*;
use super::*;

fn pw(bytes: &[u8]) -> Zeroizing<Vec<u8>> {
    Zeroizing::new(bytes.to_vec())
}

// --- Happy path: full matrix -----------------------------------------

#[test]
fn round_trips_across_the_full_cipher_kdf_compression_matrix() {
    for cipher_id in [CIPHER_AES256_CBC, CIPHER_CHACHA20] {
        for kdf_uuid in [KDF_ARGON2D, KDF_ARGON2ID] {
            for compression in [0u32, 1u32] {
                let opts = EncodeOptions {
                    cipher_id,
                    kdf_uuid,
                    compression,
                    ..Default::default()
                };
                let fixture = encode_kdbx4(&opts);
                let records = decode(&fixture.bytes, &pw(b"correct horse battery staple"))
                    .unwrap_or_else(|e| {
                        panic!("cipher={cipher_id:?} kdf={kdf_uuid:?} compression={compression}: {e}")
                    });
                assert_eq!(records.len(), 1);
                assert_eq!(records[0].kind, PortableRecordKind::Login);
                assert_eq!(records[0].title, "GitHub");
                assert_eq!(records[0].username.as_deref(), Some("alice"));
                assert_eq!(
                    records[0].password.as_deref().map(String::as_str),
                    Some("hunter2-super-secret")
                );
                assert_eq!(records[0].url.as_deref(), Some("https://github.example"));
            }
        }
    }
}

// --- Entry-kind mapping ------------------------------------------------

#[test]
fn notes_only_entry_becomes_a_secure_note() {
    let opts = EncodeOptions {
        entries: vec![TestEntry {
            title: "Wifi",
            notes: Some("network password: hunter2"),
            ..Default::default()
        }],
        ..Default::default()
    };
    let fixture = encode_kdbx4(&opts);
    let records = decode(&fixture.bytes, &pw(b"correct horse battery staple")).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].kind, PortableRecordKind::SecureNote);
    assert_eq!(records[0].notes.as_deref(), Some("network password: hunter2"));
}

#[test]
fn otp_field_becomes_a_second_totp_record() {
    let opts = EncodeOptions {
        entries: vec![TestEntry {
            title: "AWS Root",
            username: Some("root"),
            password: Some("pw"),
            otp: Some("JBSWY3DPEHPK3PXP"),
            ..Default::default()
        }],
        ..Default::default()
    };
    let fixture = encode_kdbx4(&opts);
    let records = decode(&fixture.bytes, &pw(b"correct horse battery staple")).unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].kind, PortableRecordKind::Login);
    assert_eq!(records[1].kind, PortableRecordKind::Totp);
    assert_eq!(records[1].title, "AWS Root");
    assert_eq!(
        records[1].totp_seed.as_deref().map(String::as_str),
        Some("JBSWY3DPEHPK3PXP")
    );
}

#[test]
fn totp_seed_field_name_variant_is_also_recognized() {
    let opts = EncodeOptions {
        entries: vec![TestEntry {
            title: "Legacy",
            username: Some("bob"),
            password: Some("pw"),
            custom_fields: vec![("TOTP Seed", "JBSWY3DPEHPK3PXP")],
            ..Default::default()
        }],
        ..Default::default()
    };
    let fixture = encode_kdbx4(&opts);
    let records = decode(&fixture.bytes, &pw(b"correct horse battery staple")).unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(records[1].kind, PortableRecordKind::Totp);
}

#[test]
fn unrecognized_string_keys_become_custom_fields() {
    let opts = EncodeOptions {
        entries: vec![TestEntry {
            title: "Service",
            username: Some("carol"),
            password: Some("pw"),
            custom_fields: vec![("api_key", "sk-abc123"), ("region", "us-east-1")],
            ..Default::default()
        }],
        ..Default::default()
    };
    let fixture = encode_kdbx4(&opts);
    let records = decode(&fixture.bytes, &pw(b"correct horse battery staple")).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].custom_fields.get("api_key").map(|z| (**z).clone()),
        Some("sk-abc123".to_owned())
    );
    assert_eq!(
        records[0].custom_fields.get("region").map(|z| (**z).clone()),
        Some("us-east-1".to_owned())
    );
}

#[test]
fn multiple_entries_all_decode() {
    let opts = EncodeOptions {
        entries: vec![
            TestEntry {
                title: "One",
                username: Some("a"),
                password: Some("pw1"),
                ..Default::default()
            },
            TestEntry {
                title: "Two",
                username: Some("b"),
                password: Some("pw2"),
                ..Default::default()
            },
            TestEntry {
                title: "Three",
                notes: Some("just a note"),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let fixture = encode_kdbx4(&opts);
    let records = decode(&fixture.bytes, &pw(b"correct horse battery staple")).unwrap();
    assert_eq!(records.len(), 3);
    assert_eq!(records[0].title, "One");
    assert_eq!(records[1].title, "Two");
    assert_eq!(records[2].kind, PortableRecordKind::SecureNote);
}

// --- Wrong password / corruption indistinguishability (gate 11) -------

#[test]
fn wrong_password_and_bit_corruption_produce_the_identical_error_message() {
    let fixture = encode_kdbx4(&EncodeOptions::default());

    let wrong_password_err =
        decode(&fixture.bytes, &pw(b"not the right password")).unwrap_err();

    let mut corrupted = fixture.bytes.clone();
    let last = corrupted.len() - 1;
    corrupted[last] ^= 0xFF;
    let corrupted_err = decode(&corrupted, &pw(b"correct horse battery staple")).unwrap_err();

    let ImportError::Adapter(wrong_password_message) = wrong_password_err else {
        panic!("expected Adapter error for wrong password, got {wrong_password_err:?}");
    };
    let ImportError::Adapter(corrupted_message) = corrupted_err else {
        panic!("expected Adapter error for corruption, got {corrupted_err:?}");
    };
    assert_eq!(wrong_password_message, corrupted_message);
    assert_eq!(wrong_password_message, "wrong password or corrupt file");
}

#[test]
fn header_integrity_hash_mismatch_is_wrong_password_or_corrupt() {
    let mut fixture = encode_kdbx4(&EncodeOptions::default());
    // The header hash immediately follows the header bytes; corrupt
    // its first byte.
    let header_len = fixture.body_offset - 64;
    fixture.bytes[header_len] ^= 0xFF;
    let err = decode(&fixture.bytes, &pw(b"correct horse battery staple")).unwrap_err();
    assert!(matches!(err, ImportError::Adapter(m) if m == "wrong password or corrupt file"));
}

// --- Block-stream HMAC failure at a non-zero index (gate 14) ----------

#[test]
fn block_stream_hmac_failure_at_a_non_zero_index_is_rejected() {
    let opts = EncodeOptions {
        cipher_id: CIPHER_CHACHA20, // stream cipher: ciphertext offset == plaintext offset
        entries: vec![TestEntry {
            title: "Long Enough Entry To Span Multiple Blocks",
            username: Some("someone-with-a-fairly-long-username-value"),
            password: Some("a-fairly-long-password-value-to-force-more-blocks"),
            url: Some("https://example.test/a/pretty/long/path/value"),
            notes: Some("some notes text that adds more bytes to the body"),
            ..Default::default()
        }],
        block_size: 24,
        ..Default::default()
    };
    let fixture = encode_kdbx4(&opts);
    let plaintext_offset = fixture
        .second_block_hmac_plaintext_offset
        .expect("fixture must contain at least two real blocks");

    let mut corrupted = fixture.bytes.clone();
    let ciphertext_offset = fixture.body_offset + plaintext_offset;
    corrupted[ciphertext_offset] ^= 0xFF;

    let err = decode(&corrupted, &pw(b"correct horse battery staple")).unwrap_err();
    assert!(matches!(err, ImportError::Adapter(m) if m == "wrong password or corrupt file"));
}

// --- KDF cost ceilings, proven never-called (gate 12) ------------------

fn kdf_calls() -> usize {
    KDF_CALLS.with(|c| c.get())
}

#[test]
fn kdf_memory_ceiling_is_enforced_before_the_kdf_is_ever_called() {
    let before = kdf_calls();
    let kdf_params = write_variant_dictionary(&[
        ("$UUID", VariantValue::ByteArray(KDF_ARGON2ID.to_vec())),
        ("S", VariantValue::ByteArray(vec![0x22u8; 16])),
        ("M", VariantValue::UInt64(MAX_KDF_MEMORY_KIB * 1024 + 1)),
        ("I", VariantValue::UInt64(1)),
        ("P", VariantValue::UInt32(1)),
        ("V", VariantValue::UInt32(0x13)),
    ]);
    let header = write_outer_header(4, CIPHER_AES256_CBC, 0, [0x11; 32], &[0u8; 16], &kdf_params);
    let mut bytes = header.clone();
    bytes.extend_from_slice(&coding_adventures_sha256::sha256(&header));
    bytes.extend_from_slice(&[0u8; 32]); // never-checked placeholder HMAC

    let err = decode(&bytes, &pw(b"anything")).unwrap_err();
    assert!(matches!(err, ImportError::TooLarge("MAX_KDF_MEMORY_KIB")));
    assert_eq!(kdf_calls(), before, "Argon2 must never be invoked");
}

#[test]
fn kdf_iterations_ceiling_is_enforced_before_the_kdf_is_ever_called() {
    let before = kdf_calls();
    let kdf_params = write_variant_dictionary(&[
        ("$UUID", VariantValue::ByteArray(KDF_ARGON2ID.to_vec())),
        ("S", VariantValue::ByteArray(vec![0x22u8; 16])),
        ("M", VariantValue::UInt64(8 * 1024)),
        ("I", VariantValue::UInt64(MAX_KDF_ITERATIONS + 1)),
        ("P", VariantValue::UInt32(1)),
        ("V", VariantValue::UInt32(0x13)),
    ]);
    let header = write_outer_header(4, CIPHER_AES256_CBC, 0, [0x11; 32], &[0u8; 16], &kdf_params);
    let mut bytes = header.clone();
    bytes.extend_from_slice(&coding_adventures_sha256::sha256(&header));
    bytes.extend_from_slice(&[0u8; 32]);

    let err = decode(&bytes, &pw(b"anything")).unwrap_err();
    assert!(matches!(err, ImportError::TooLarge("MAX_KDF_ITERATIONS")));
    assert_eq!(kdf_calls(), before, "Argon2 must never be invoked");
}

#[test]
fn kdf_parallelism_ceiling_is_enforced_before_the_kdf_is_ever_called() {
    let before = kdf_calls();
    let kdf_params = write_variant_dictionary(&[
        ("$UUID", VariantValue::ByteArray(KDF_ARGON2ID.to_vec())),
        ("S", VariantValue::ByteArray(vec![0x22u8; 16])),
        ("M", VariantValue::UInt64(8 * 1024)),
        ("I", VariantValue::UInt64(1)),
        ("P", VariantValue::UInt32(MAX_KDF_PARALLELISM + 1)),
        ("V", VariantValue::UInt32(0x13)),
    ]);
    let header = write_outer_header(4, CIPHER_AES256_CBC, 0, [0x11; 32], &[0u8; 16], &kdf_params);
    let mut bytes = header.clone();
    bytes.extend_from_slice(&coding_adventures_sha256::sha256(&header));
    bytes.extend_from_slice(&[0u8; 32]);

    let err = decode(&bytes, &pw(b"anything")).unwrap_err();
    assert!(matches!(err, ImportError::TooLarge("MAX_KDF_PARALLELISM")));
    assert_eq!(kdf_calls(), before, "Argon2 must never be invoked");
}

// --- Named rejections (gate 13) ----------------------------------------

#[test]
fn kdbx3_major_version_is_rejected_by_version_number() {
    let opts = EncodeOptions {
        major_version: 3,
        ..Default::default()
    };
    let fixture = encode_kdbx4(&opts);
    let err = decode(&fixture.bytes, &pw(b"correct horse battery staple")).unwrap_err();
    assert!(matches!(err, ImportError::UnsupportedVersion(3)));
}

#[test]
fn aes_kdf_is_rejected_by_name() {
    let opts = EncodeOptions {
        kdf_uuid: KDF_AES_KDF,
        ..Default::default()
    };
    // encode_kdbx4 defaults its internal KdfVariant selection to
    // Argon2id whenever kdf_uuid != KDF_ARGON2D, which would derive
    // real keys under the wrong label for an AES-KDF fixture -- but
    // decode() rejects the file by its declared $UUID before any of
    // that matters, so the mismatch is harmless here.
    let fixture = encode_kdbx4(&opts);
    let err = decode(&fixture.bytes, &pw(b"correct horse battery staple")).unwrap_err();
    assert!(matches!(err, ImportError::Adapter(m) if m.contains("AES-KDF")));
}

#[test]
fn aes128_cbc_outer_cipher_is_rejected_by_name() {
    let opts = EncodeOptions {
        cipher_id: CIPHER_AES128_CBC,
        ..Default::default()
    };
    let fixture = encode_kdbx4(&opts);
    let err = decode(&fixture.bytes, &pw(b"correct horse battery staple")).unwrap_err();
    assert!(matches!(err, ImportError::Adapter(m) if m.contains("AES128-CBC")));
}

#[test]
fn twofish_cbc_outer_cipher_is_rejected_by_name() {
    let opts = EncodeOptions {
        cipher_id: CIPHER_TWOFISH_CBC,
        ..Default::default()
    };
    let fixture = encode_kdbx4(&opts);
    let err = decode(&fixture.bytes, &pw(b"correct horse battery staple")).unwrap_err();
    assert!(matches!(err, ImportError::Adapter(m) if m.contains("Twofish-CBC")));
}

#[test]
fn salsa20_inner_stream_is_rejected_by_name() {
    let opts = EncodeOptions {
        inner_stream_id: INNER_STREAM_SALSA20,
        ..Default::default()
    };
    let fixture = encode_kdbx4(&opts);
    let err = decode(&fixture.bytes, &pw(b"correct horse battery staple")).unwrap_err();
    assert!(matches!(err, ImportError::Adapter(m) if m.contains("Salsa20")));
}

#[test]
fn unsupported_argon2_version_is_rejected() {
    // Built from the low-level header pieces directly (like the KDF
    // bound-violation tests) rather than through `encode_kdbx4`'s full
    // pipeline: that pipeline calls the real `derive_keys` to build a
    // genuinely decodable fixture, which would itself panic on a
    // rejected Argon2 version before `decode()` ever got a chance to
    // reject it. `decode()` fails at key derivation here (after the
    // header hash check, before ever reaching the body), so no real
    // body is needed.
    let kdf_params = write_variant_dictionary(&[
        ("$UUID", VariantValue::ByteArray(KDF_ARGON2ID.to_vec())),
        ("S", VariantValue::ByteArray(vec![0x22u8; 16])),
        ("M", VariantValue::UInt64(8 * 1024)),
        ("I", VariantValue::UInt64(1)),
        ("P", VariantValue::UInt32(1)),
        ("V", VariantValue::UInt32(0x10)),
    ]);
    let header = write_outer_header(4, CIPHER_AES256_CBC, 0, [0x11; 32], &[0u8; 16], &kdf_params);
    let mut bytes = header.clone();
    bytes.extend_from_slice(&coding_adventures_sha256::sha256(&header));
    bytes.extend_from_slice(&[0u8; 32]); // never-checked placeholder HMAC

    let err = decode(&bytes, &pw(b"correct horse battery staple")).unwrap_err();
    assert!(matches!(err, ImportError::Adapter(m) if m.contains("only Argon2 v1.3")));
}

// --- Structural / malformed-input matrix (gate 15) ---------------------

#[test]
fn rejects_oversize_container() {
    let big = vec![0u8; MAX_SOURCE_BYTES + 1];
    let err = decode(&big, &pw(b"x")).unwrap_err();
    assert!(matches!(err, ImportError::TooLarge("MAX_SOURCE_BYTES")));
}

#[test]
fn rejects_truncated_source() {
    let err = decode(&[0u8; 4], &pw(b"x")).unwrap_err();
    assert!(matches!(err, ImportError::Decode(_)));
}

#[test]
fn rejects_bad_signature() {
    let bytes = vec![0u8; 20];
    let err = decode(&bytes, &pw(b"x")).unwrap_err();
    assert!(matches!(err, ImportError::Decode(_)));
}

#[test]
fn rejects_truncated_header() {
    let fixture = encode_kdbx4(&EncodeOptions::default());
    // Cut off partway through the outer header, well before its
    // terminator.
    let truncated_bytes = &fixture.bytes[..20];
    let err = decode(truncated_bytes, &pw(b"correct horse battery staple")).unwrap_err();
    assert!(matches!(err, ImportError::Decode(_)));
}

#[test]
fn rejects_truncated_block_stream() {
    let fixture = encode_kdbx4(&EncodeOptions::default());
    // Cut off a few bytes from the very end -- inside the encrypted
    // body, after the header is fully intact.
    let truncated_bytes = &fixture.bytes[..fixture.bytes.len() - 3];
    let err = decode(truncated_bytes, &pw(b"correct horse battery staple"));
    assert!(err.is_err());
}

#[test]
fn rejects_invalid_utf8_in_decompressed_xml() {
    // Build a fixture the normal way, then splice invalid UTF-8 bytes
    // directly into the plaintext XML region before HMAC-framing and
    // encrypting it, so the corruption survives to the XML-decode
    // step rather than being caught earlier by an HMAC mismatch.
    let opts = EncodeOptions::default();
    let main_seed = [0x11u8; 32];
    let iv: Vec<u8> = (0u8..16).collect();
    let kdf_salt = [0x22u8; 16];
    let kdf_params = write_variant_dictionary(&[
        ("$UUID", VariantValue::ByteArray(KDF_ARGON2ID.to_vec())),
        ("S", VariantValue::ByteArray(kdf_salt.to_vec())),
        ("M", VariantValue::UInt64(8 * 1024)),
        ("I", VariantValue::UInt64(1)),
        ("P", VariantValue::UInt32(1)),
        ("V", VariantValue::UInt32(0x13)),
    ]);
    let header_bytes =
        write_outer_header(4, CIPHER_AES256_CBC, 0, main_seed, &iv, &kdf_params);
    let header_hash = coding_adventures_sha256::sha256(&header_bytes);
    let kdf = KdfConfig {
        variant: KdfVariant::Argon2id,
        salt: kdf_salt.to_vec(),
        iterations: 1,
        memory_kib: 8,
        parallelism: 1,
        version: 0x13,
    };
    let password = pw(b"correct horse battery staple");
    let derived = derive_keys(&password, &main_seed, &kdf).unwrap();
    let header_hmac_key = block_hmac_key(u64::MAX, &derived.hmac_key_base);
    let header_hmac = coding_adventures_hmac::hmac_sha256(&header_hmac_key[..], &header_bytes).unwrap();

    let inner_stream_key_raw = [0x33u8; 64];
    let mut inner_header = Vec::new();
    write_tlv_field(&mut inner_header, INNER_FIELD_STREAM_ID, &INNER_STREAM_CHACHA20.to_le_bytes());
    write_tlv_field(&mut inner_header, INNER_FIELD_STREAM_KEY, &inner_stream_key_raw);
    write_tlv_field(&mut inner_header, 0, &[]);
    let mut inner_plain = inner_header;
    // Invalid UTF-8: a lone continuation byte.
    inner_plain.extend_from_slice(&[0xC3, 0x28]);

    let (block_stream, _) = write_hmac_block_stream(&inner_plain, &derived.hmac_key_base, 24);
    let body =
        coding_adventures_aes_modes::cbc_encrypt(&block_stream, &derived.encryption_key[..], &iv)
            .unwrap();

    let mut bytes = header_bytes;
    bytes.extend_from_slice(&header_hash);
    bytes.extend_from_slice(&header_hmac);
    bytes.extend_from_slice(&body);
    let _ = opts; // silence unused-field warning if defaults change

    let err = decode(&bytes, &password).unwrap_err();
    assert!(matches!(err, ImportError::Decode(_)));
}

#[test]
fn rejects_malformed_base64_in_a_protected_value() {
    // Same technique as the invalid-UTF-8 test: hand-build the inner
    // plaintext so the corruption lands inside the XML, past every
    // HMAC/hash check.
    let main_seed = [0x11u8; 32];
    let iv: Vec<u8> = (0u8..16).collect();
    let kdf_salt = [0x22u8; 16];
    let kdf_params = write_variant_dictionary(&[
        ("$UUID", VariantValue::ByteArray(KDF_ARGON2ID.to_vec())),
        ("S", VariantValue::ByteArray(kdf_salt.to_vec())),
        ("M", VariantValue::UInt64(8 * 1024)),
        ("I", VariantValue::UInt64(1)),
        ("P", VariantValue::UInt32(1)),
        ("V", VariantValue::UInt32(0x13)),
    ]);
    let header_bytes =
        write_outer_header(4, CIPHER_AES256_CBC, 0, main_seed, &iv, &kdf_params);
    let header_hash = coding_adventures_sha256::sha256(&header_bytes);
    let kdf = KdfConfig {
        variant: KdfVariant::Argon2id,
        salt: kdf_salt.to_vec(),
        iterations: 1,
        memory_kib: 8,
        parallelism: 1,
        version: 0x13,
    };
    let password = pw(b"correct horse battery staple");
    let derived = derive_keys(&password, &main_seed, &kdf).unwrap();
    let header_hmac_key = block_hmac_key(u64::MAX, &derived.hmac_key_base);
    let header_hmac = coding_adventures_hmac::hmac_sha256(&header_hmac_key[..], &header_bytes).unwrap();

    let inner_stream_key_raw = [0x33u8; 64];
    let mut inner_header = Vec::new();
    write_tlv_field(&mut inner_header, INNER_FIELD_STREAM_ID, &INNER_STREAM_CHACHA20.to_le_bytes());
    write_tlv_field(&mut inner_header, INNER_FIELD_STREAM_KEY, &inner_stream_key_raw);
    write_tlv_field(&mut inner_header, 0, &[]);

    let xml = "<KeePassFile><Root><Group><Entry><String><Key>Title</Key><Value>x</Value></String>\
               <String><Key>Password</Key><Value Protected=\"True\">not-valid-base64!!</Value></String>\
               </Entry></Group></Root></KeePassFile>";
    let mut inner_plain = inner_header;
    inner_plain.extend_from_slice(xml.as_bytes());

    let (block_stream, _) = write_hmac_block_stream(&inner_plain, &derived.hmac_key_base, 24);
    let body =
        coding_adventures_aes_modes::cbc_encrypt(&block_stream, &derived.encryption_key[..], &iv)
            .unwrap();

    let mut bytes = header_bytes;
    bytes.extend_from_slice(&header_hash);
    bytes.extend_from_slice(&header_hmac);
    bytes.extend_from_slice(&body);

    let err = decode(&bytes, &password).unwrap_err();
    assert!(matches!(err, ImportError::Decode(_)));
}

#[test]
fn decompressed_size_at_and_past_the_ceiling_is_rejected_before_materializing() {
    // Exercises the private `decompress_body` helper directly with a
    // tiny ceiling, rather than the full pipeline with a real
    // MAX_DECOMPRESSED_BYTES-sized (256 MiB) fixture -- proving the
    // bound is enforced *during* inflation without needing gigabytes
    // of test data.
    let payload = vec![b'a'; 1_000];
    let compressed = deflate::compress(&payload).unwrap();
    // Exactly at the ceiling: still fits.
    let at_ceiling = decompress_body(&compressed, payload.len());
    assert!(at_ceiling.is_ok());
    // One byte past: rejected.
    let past_ceiling = decompress_body(&compressed, payload.len() - 1);
    assert!(matches!(past_ceiling, Err(ImportError::TooLarge("MAX_DECOMPRESSED_BYTES"))));
}

// --- Protected-value collection bounds (pre-merge security review) -----
//
// `collect_protected_ciphertexts` runs *before* `decrypt_protected_values`
// allocates a keystream sized to the combined ciphertext length, so both
// of its own bounds (MAX_PROTECTED_VALUES, and a per-value MAX_FIELD_LEN
// check) are exercised directly against that function, the same way
// `decompressed_size_at_and_past_the_ceiling_is_rejected_before_materializing`
// exercises `decompress_body` directly rather than through a full fixture.

fn protected_value_entry(base64_value: &str) -> XmlElement {
    XmlElement {
        namespace_uri: None,
        local_name: "Entry".to_string(),
        attributes: Vec::new(),
        children: vec![XmlNode::Element(Box::new(XmlElement {
            namespace_uri: None,
            local_name: "String".to_string(),
            attributes: Vec::new(),
            children: vec![
                XmlNode::Element(Box::new(XmlElement {
                    namespace_uri: None,
                    local_name: "Key".to_string(),
                    attributes: Vec::new(),
                    children: vec![XmlNode::Text("Password".to_string())],
                })),
                XmlNode::Element(Box::new(XmlElement {
                    namespace_uri: None,
                    local_name: "Value".to_string(),
                    attributes: vec![XmlAttribute {
                        namespace_uri: None,
                        local_name: "Protected".to_string(),
                        value: "True".to_string(),
                    }],
                    children: vec![XmlNode::Text(base64_value.to_string())],
                })),
            ],
        }))],
    }
}

fn wrap_root(children: Vec<XmlNode>) -> XmlElement {
    XmlElement {
        namespace_uri: None,
        local_name: "Root".to_string(),
        attributes: Vec::new(),
        children,
    }
}

#[test]
fn collect_protected_ciphertexts_rejects_a_single_oversized_value_before_decryption() {
    let oversized = vec![b'x'; MAX_FIELD_LEN + 1];
    let root = wrap_root(vec![XmlNode::Element(Box::new(protected_value_entry(
        &encode_base64(&oversized),
    )))]);
    let mut out = Vec::new();
    let err = collect_protected_ciphertexts(&root, &mut out).unwrap_err();
    assert!(matches!(err, ImportError::TooLarge("MAX_FIELD_LEN")));
}

#[test]
fn collect_protected_ciphertexts_accepts_a_value_exactly_at_the_field_len_ceiling() {
    let at_ceiling = vec![b'x'; MAX_FIELD_LEN];
    let root = wrap_root(vec![XmlNode::Element(Box::new(protected_value_entry(
        &encode_base64(&at_ceiling),
    )))]);
    let mut out = Vec::new();
    collect_protected_ciphertexts(&root, &mut out).unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].len(), MAX_FIELD_LEN);
}

#[test]
fn collect_protected_ciphertexts_rejects_more_than_max_protected_values() {
    // Every entry carries one empty (0-byte) protected value -- cheap to
    // construct MAX_PROTECTED_VALUES + 1 of, and irrelevant to this
    // bound: it is a pure count cap, independent of per-value size.
    let empty_b64 = encode_base64(&[]);
    let entries: Vec<XmlNode> = (0..=MAX_PROTECTED_VALUES)
        .map(|_| XmlNode::Element(Box::new(protected_value_entry(&empty_b64))))
        .collect();
    let root = wrap_root(entries);
    let mut out = Vec::new();
    let err = collect_protected_ciphertexts(&root, &mut out).unwrap_err();
    assert!(matches!(err, ImportError::TooLarge("MAX_PROTECTED_VALUES")));
    assert_eq!(out.len(), MAX_PROTECTED_VALUES);
}

// --- gzip container stripper -------------------------------------------

#[test]
fn gzip_wrap_and_strip_round_trips() {
    let payload = b"hello, kdbx compressed body";
    let compressed = deflate::compress(payload).unwrap();
    let wrapped = gzip_wrap(&compressed);
    let stripped = strip_gzip_container(&wrapped).unwrap();
    assert_eq!(stripped, compressed.as_slice());
    let inflated = deflate::decompress(stripped).unwrap();
    assert_eq!(inflated, payload);
}

#[test]
fn strip_gzip_container_rejects_bad_magic() {
    let err = strip_gzip_container(&[0u8; 32]).unwrap_err();
    assert!(matches!(err, ImportError::Decode(_)));
}

#[test]
fn strip_gzip_container_rejects_too_short_input() {
    let err = strip_gzip_container(&[0x1f, 0x8b, 0x08, 0x00]).unwrap_err();
    assert!(matches!(err, ImportError::Decode(_)));
}

// --- base64 --------------------------------------------------------

#[test]
fn base64_round_trips() {
    for payload in [
        &b""[..],
        &b"f"[..],
        &b"fo"[..],
        &b"foo"[..],
        &b"foob"[..],
        &b"fooba"[..],
        &b"foobar"[..],
        &[0u8, 1, 2, 3, 4, 5, 255, 254][..],
    ] {
        let encoded = encode_base64(payload);
        let decoded = decode_base64(&encoded).unwrap();
        assert_eq!(decoded, payload);
    }
}

#[test]
fn base64_rejects_bad_length() {
    assert!(decode_base64("abc").is_err());
}

#[test]
fn base64_rejects_invalid_character() {
    assert!(decode_base64("ab!=").is_err());
}

#[test]
fn base64_rejects_padding_in_a_non_final_block() {
    assert!(decode_base64("ab==abcd").is_err());
}

#[test]
fn base64_accepts_whitespace_between_groups() {
    let decoded = decode_base64("Zm9v\nYmFy").unwrap();
    assert_eq!(decoded, b"foobar");
}

// --- VariantDictionary ---------------------------------------------

#[test]
fn variant_dictionary_round_trips_every_type_tag() {
    let entries: Vec<(&str, VariantValue)> = vec![
        ("u32", VariantValue::UInt32(42)),
        ("u64", VariantValue::UInt64(1_000_000_000_000)),
        ("bool", VariantValue::Bool(true)),
        ("i32", VariantValue::Int32(-7)),
        ("i64", VariantValue::Int64(-9_000_000_000)),
        ("str", VariantValue::String("hello".to_owned())),
        ("bytes", VariantValue::ByteArray(vec![1, 2, 3])),
    ];
    let encoded = write_variant_dictionary(&entries);
    let decoded = parse_variant_dictionary(&encoded).unwrap();
    assert_eq!(decoded.len(), 7);
    assert!(matches!(decoded.get("u32"), Some(VariantValue::UInt32(42))));
    assert!(matches!(decoded.get("bool"), Some(VariantValue::Bool(true))));
    assert!(matches!(decoded.get("str"), Some(VariantValue::String(s)) if s == "hello"));
}

#[test]
fn variant_dictionary_rejects_unknown_type_tag() {
    let mut bytes = 0x0100u16.to_le_bytes().to_vec();
    bytes.push(0xEE); // not a recognized type tag
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.push(b'x');
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.push(0);
    let err = parse_variant_dictionary(&bytes).unwrap_err();
    assert!(matches!(err, ImportError::Decode(_)));
}

#[test]
fn variant_dictionary_rejects_truncated_entry() {
    let mut bytes = 0x0100u16.to_le_bytes().to_vec();
    bytes.push(0x04); // UInt32
    bytes.extend_from_slice(&100u32.to_le_bytes()); // claims a huge key length
    let err = parse_variant_dictionary(&bytes).unwrap_err();
    assert!(matches!(err, ImportError::Decode(_)));
}

// --- Empty password (keyfile-only databases fail the same way, §8.6) --

#[test]
fn empty_password_is_passed_through_and_fails_like_any_wrong_password() {
    let fixture = encode_kdbx4(&EncodeOptions::default());
    let err = decode(&fixture.bytes, &pw(b"")).unwrap_err();
    assert!(matches!(err, ImportError::Adapter(m) if m == "wrong password or corrupt file"));
}

// --- Send + Sync of the produced records (sanity) -----------------

#[test]
fn decode_result_records_are_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Vec<PortableRecord>>();
}
