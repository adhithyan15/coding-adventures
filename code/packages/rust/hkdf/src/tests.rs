use super::*;

/// Helper: decode a hex string to bytes.
fn h(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

/// Helper: encode bytes to hex string.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn fixed_extract_sha256_matches_rfc5869_tc1() {
    let ikm = h("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b");
    let salt = h("000102030405060708090a0b0c");
    let prk = hkdf_extract_fixed(&salt, &ikm, FixedHkdfHash::Sha256).unwrap();

    assert_eq!(prk.algorithm(), FixedHkdfHash::Sha256);
    assert_eq!(
        hex(prk.as_bytes()),
        "077709362c2e32df0ddc3f0dc47bba6390b6c73bb50f9c3122ec844ad7c2b3e5"
    );
}

#[test]
fn fixed_extract_sha384_matches_rfc4231_tc2_prf() {
    let prk = hkdf_extract_fixed(
        b"Jefe",
        b"what do ya want for nothing?",
        FixedHkdfHash::Sha384,
    )
    .unwrap();

    assert_eq!(prk.algorithm(), FixedHkdfHash::Sha384);
    assert_eq!(
        hex(prk.as_bytes()),
        "af45d2e376484031617f78d2b58a6b1b9c7ef464f5a01b47e42ec3736322445e8e2240ca5e69e2c78b3239ecfab21649"
    );
}

#[test]
fn fixed_extract_uses_hash_len_zero_default_salt() {
    let sha256 = hkdf_extract_fixed(&[], b"ikm", FixedHkdfHash::Sha256).unwrap();
    let legacy = hkdf_extract(&[], b"ikm", HashAlgorithm::Sha256);
    assert_eq!(sha256.as_bytes(), legacy.as_slice());

    let sha384 = hkdf_extract_fixed(&[], b"ikm", FixedHkdfHash::Sha384).unwrap();
    let expected_sha384 = hmac_sha384(&[0u8; 48], b"ikm").unwrap();
    assert_eq!(sha384.as_bytes(), expected_sha384.as_slice());
}

#[test]
fn fixed_prk_import_accepts_exact_sha256_and_sha384_lengths() {
    for algorithm in [FixedHkdfHash::Sha256, FixedHkdfHash::Sha384] {
        let bytes: Vec<u8> = (0..algorithm.hash_len())
            .map(|index| (index as u8).wrapping_mul(17).wrapping_add(3))
            .collect();
        let imported = HkdfPrk::import_exact(algorithm, &bytes).unwrap();

        assert_eq!(imported.algorithm(), algorithm);
        assert_eq!(imported.as_bytes(), bytes);
        if algorithm == FixedHkdfHash::Sha256 {
            assert!(imported.bytes[32..].iter().all(|byte| *byte == 0));
        }
    }
}

#[test]
fn fixed_prk_import_rejects_every_non_exact_boundary_without_secret_data() {
    for algorithm in [FixedHkdfHash::Sha256, FixedHkdfHash::Sha384] {
        let expected = algorithm.hash_len();
        for actual in [0, 1, expected - 1, expected + 1, 49] {
            let bytes = vec![0xA5; actual];
            let error = HkdfPrk::import_exact(algorithm, &bytes).unwrap_err();

            assert_eq!(error, HkdfPrkImportError::InvalidLength);
            assert_eq!(
                error.to_string(),
                "HKDF pseudorandom key must exactly match the selected hash length"
            );
            assert!(!error.to_string().contains(&actual.to_string()));
            assert!(!error.to_string().contains("a5"));
        }
    }
}

#[test]
fn fixed_prk_import_expands_identically_to_the_original_owner() {
    for algorithm in [FixedHkdfHash::Sha256, FixedHkdfHash::Sha384] {
        let extracted = hkdf_extract_fixed(b"salt", b"ikm", algorithm).unwrap();
        let imported = HkdfPrk::import_exact(algorithm, extracted.as_bytes()).unwrap();
        let mut extracted_output = [0u8; 80];
        let mut imported_output = [0u8; 80];

        hkdf_expand_fixed(&extracted, b"import equivalence", &mut extracted_output).unwrap();
        hkdf_expand_fixed(&imported, b"import equivalence", &mut imported_output).unwrap();

        assert_eq!(imported_output, extracted_output);
    }
}

#[test]
fn fixed_prk_debug_redacts_secret_bytes() {
    let prk = hkdf_extract_fixed(b"salt", b"secret-ikm", FixedHkdfHash::Sha256).unwrap();
    let rendered = format!("{prk:?}");

    assert!(rendered.contains("Sha256"));
    assert!(rendered.contains("length: 32"));
    assert!(!rendered.contains(&hex(prk.as_bytes())));
}

#[test]
fn fixed_expand_sha256_matches_rfc5869_tc1() {
    let ikm = h("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b");
    let salt = h("000102030405060708090a0b0c");
    let info = h("f0f1f2f3f4f5f6f7f8f9");
    let prk = hkdf_extract_fixed(&salt, &ikm, FixedHkdfHash::Sha256).unwrap();
    let mut output = [0u8; 42];

    hkdf_expand_fixed(&prk, &info, &mut output).unwrap();

    assert_eq!(
        hex(&output),
        "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"
    );
}

#[test]
fn fixed_expand_sha384_matches_independent_vector() {
    let ikm = h("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b");
    let salt = h("000102030405060708090a0b0c");
    let info = h("f0f1f2f3f4f5f6f7f8f9");
    let prk = hkdf_extract_fixed(&salt, &ikm, FixedHkdfHash::Sha384).unwrap();
    let mut output = [0u8; 82];

    hkdf_expand_fixed(&prk, &info, &mut output).unwrap();

    assert_eq!(
        hex(&output),
        "9b5097a86038b805309076a44b3a9f38063e25b516dcbf369f394cfab43685f748b6457763e4f0204fc5d95d1da3e62587b22eb8943d0fab6bb631a2fe9df1a68c6ce5d56116a52005b3f122b88b39b7251f"
    );
}

#[test]
fn fixed_expand_sha256_empty_info_matches_rfc5869_tc3() {
    let ikm = h("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b");
    let prk = hkdf_extract_fixed(&[], &ikm, FixedHkdfHash::Sha256).unwrap();
    let mut output = [0u8; 42];

    hkdf_expand_fixed(&prk, &[], &mut output).unwrap();

    assert_eq!(
        hex(&output),
        "8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d9d201395faa4b61a96c8"
    );
}

fn reference_expand_sha384(prk: &[u8], info: &[u8], length: usize) -> Vec<u8> {
    let mut output = Vec::with_capacity(length);
    let mut previous = Vec::new();

    for counter in 1..=length.div_ceil(48) {
        let mut message = Vec::with_capacity(previous.len() + info.len() + 1);
        message.extend_from_slice(&previous);
        message.extend_from_slice(info);
        message.push(counter as u8);
        previous = hmac_sha384(prk, &message).unwrap().to_vec();
        output.extend_from_slice(&previous);
    }
    output.truncate(length);
    output
}

#[test]
fn fixed_expand_matches_compatibility_references_across_output_boundaries() {
    let info = b"fixed expand boundary context";
    for algorithm in [FixedHkdfHash::Sha256, FixedHkdfHash::Sha384] {
        let prk = hkdf_extract_fixed(b"salt", b"ikm", algorithm).unwrap();
        let hash_len = algorithm.hash_len();
        for length in [
            1,
            hash_len - 1,
            hash_len,
            hash_len + 1,
            2 * hash_len,
            2 * hash_len + 1,
            255 * hash_len,
        ] {
            let mut actual = vec![0xA5; length];
            hkdf_expand_fixed(&prk, info, &mut actual).unwrap();
            let expected = match algorithm {
                FixedHkdfHash::Sha256 => {
                    hkdf_expand(prk.as_bytes(), info, length, HashAlgorithm::Sha256).unwrap()
                }
                FixedHkdfHash::Sha384 => reference_expand_sha384(prk.as_bytes(), info, length),
            };
            assert_eq!(actual, expected, "{algorithm:?} output length {length}");
        }
    }
}

#[test]
fn fixed_expand_length_errors_do_not_modify_caller_output() {
    for algorithm in [FixedHkdfHash::Sha256, FixedHkdfHash::Sha384] {
        let prk = hkdf_extract_fixed(b"salt", b"ikm", algorithm).unwrap();
        let mut empty = [];
        assert_eq!(
            hkdf_expand_fixed(&prk, b"info", &mut empty),
            Err(HkdfError::OutputTooShort)
        );

        let maximum = 255 * algorithm.hash_len();
        let mut oversized = vec![0xA5; maximum + 1];
        assert_eq!(
            hkdf_expand_fixed(&prk, b"info", &mut oversized),
            Err(HkdfError::OutputTooLong {
                requested: maximum + 1,
                maximum,
            })
        );
        assert!(oversized.iter().all(|byte| *byte == 0xA5));
    }
}

// ═══════════════════════════════════════════════════════════════════════
// RFC 5869 Appendix A — Test Vectors
// ═══════════════════════════════════════════════════════════════════════

// ── Test Case 1: Basic SHA-256 ─────────────────────────────────────

#[test]
fn tc1_extract() {
    let ikm = h("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b");
    let salt = h("000102030405060708090a0b0c");
    let prk = hkdf_extract(&salt, &ikm, HashAlgorithm::Sha256);
    assert_eq!(
        hex(&prk),
        "077709362c2e32df0ddc3f0dc47bba6390b6c73bb50f9c3122ec844ad7c2b3e5"
    );
}

#[test]
fn tc1_expand() {
    let prk = h("077709362c2e32df0ddc3f0dc47bba6390b6c73bb50f9c3122ec844ad7c2b3e5");
    let info = h("f0f1f2f3f4f5f6f7f8f9");
    let okm = hkdf_expand(&prk, &info, 42, HashAlgorithm::Sha256).unwrap();
    assert_eq!(
        hex(&okm),
        "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"
    );
}

#[test]
fn tc1_combined() {
    let ikm = h("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b");
    let salt = h("000102030405060708090a0b0c");
    let info = h("f0f1f2f3f4f5f6f7f8f9");
    let okm = hkdf(&salt, &ikm, &info, 42, HashAlgorithm::Sha256).unwrap();
    assert_eq!(
        hex(&okm),
        "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"
    );
}

// ── Test Case 2: Longer inputs ─────────────────────────────────────

#[test]
fn tc2_extract() {
    let ikm: Vec<u8> = (0x00..=0x4fu8).collect();  // 80 bytes
    let salt: Vec<u8> = (0x60..=0xafu8).collect();  // 80 bytes
    let prk = hkdf_extract(&salt, &ikm, HashAlgorithm::Sha256);
    assert_eq!(
        hex(&prk),
        "06a6b88c5853361a06104c9ceb35b45cef760014904671014a193f40c15fc244"
    );
}

#[test]
fn tc2_expand() {
    let prk = h("06a6b88c5853361a06104c9ceb35b45cef760014904671014a193f40c15fc244");
    let info: Vec<u8> = (0xb0..=0xffu8).collect();  // 80 bytes
    let okm = hkdf_expand(&prk, &info, 82, HashAlgorithm::Sha256).unwrap();
    assert_eq!(
        hex(&okm),
        "b11e398dc80327a1c8e7f78c596a49344f012eda2d4efad8a050cc4c19afa97c59045a99cac7827271cb41c65e590e09da3275600c2f09b8367793a9aca3db71cc30c58179ec3e87c14c01d5c1f3434f1d87"
    );
}

#[test]
fn tc2_combined() {
    let ikm: Vec<u8> = (0x00..=0x4fu8).collect();
    let salt: Vec<u8> = (0x60..=0xafu8).collect();
    let info: Vec<u8> = (0xb0..=0xffu8).collect();
    let okm = hkdf(&salt, &ikm, &info, 82, HashAlgorithm::Sha256).unwrap();
    assert_eq!(
        hex(&okm),
        "b11e398dc80327a1c8e7f78c596a49344f012eda2d4efad8a050cc4c19afa97c59045a99cac7827271cb41c65e590e09da3275600c2f09b8367793a9aca3db71cc30c58179ec3e87c14c01d5c1f3434f1d87"
    );
}

// ── Test Case 3: Empty salt and info ───────────────────────────────

#[test]
fn tc3_extract() {
    let ikm = h("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b");
    let prk = hkdf_extract(&[], &ikm, HashAlgorithm::Sha256);
    assert_eq!(
        hex(&prk),
        "19ef24a32c717b167f33a91d6f648bdf96596776afdb6377ac434c1c293ccb04"
    );
}

#[test]
fn tc3_expand() {
    let prk = h("19ef24a32c717b167f33a91d6f648bdf96596776afdb6377ac434c1c293ccb04");
    let okm = hkdf_expand(&prk, &[], 42, HashAlgorithm::Sha256).unwrap();
    assert_eq!(
        hex(&okm),
        "8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d9d201395faa4b61a96c8"
    );
}

#[test]
fn tc3_combined() {
    let ikm = h("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b");
    let okm = hkdf(&[], &ikm, &[], 42, HashAlgorithm::Sha256).unwrap();
    assert_eq!(
        hex(&okm),
        "8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d9d201395faa4b61a96c8"
    );
}

// ═══════════════════════════════════════════════════════════════════════
// Edge Cases
// ═══════════════════════════════════════════════════════════════════════

#[test]
fn expand_exactly_hash_len() {
    let prk = h("077709362c2e32df0ddc3f0dc47bba6390b6c73bb50f9c3122ec844ad7c2b3e5");
    let okm = hkdf_expand(&prk, b"test", 32, HashAlgorithm::Sha256).unwrap();
    assert_eq!(okm.len(), 32);
}

#[test]
fn expand_one_byte() {
    let prk = vec![0x01u8; 32];
    let okm = hkdf_expand(&prk, &[], 1, HashAlgorithm::Sha256).unwrap();
    assert_eq!(okm.len(), 1);
}

#[test]
fn expand_max_length_sha256() {
    let prk = vec![0x01u8; 32];
    let okm = hkdf_expand(&prk, &[], 255 * 32, HashAlgorithm::Sha256).unwrap();
    assert_eq!(okm.len(), 8160);
}

#[test]
fn expand_exceeds_max_length() {
    let prk = vec![0x01u8; 32];
    let result = hkdf_expand(&prk, &[], 255 * 32 + 1, HashAlgorithm::Sha256);
    assert!(matches!(result, Err(HkdfError::OutputTooLong { .. })));
}

#[test]
fn expand_zero_length() {
    let prk = vec![0x01u8; 32];
    let result = hkdf_expand(&prk, &[], 0, HashAlgorithm::Sha256);
    assert!(matches!(result, Err(HkdfError::OutputTooShort)));
}

#[test]
fn sha512_basic() {
    let ikm = h("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b");
    let salt = h("000102030405060708090a0b0c");
    let prk = hkdf_extract(&salt, &ikm, HashAlgorithm::Sha512);
    assert_eq!(prk.len(), 64);
    let okm = hkdf_expand(&prk, b"info", 64, HashAlgorithm::Sha512).unwrap();
    assert_eq!(okm.len(), 64);
}

#[test]
fn sha512_empty_salt() {
    let ikm = vec![0xabu8; 32];
    let prk = hkdf_extract(&[], &ikm, HashAlgorithm::Sha512);
    assert_eq!(prk.len(), 64);
}

#[test]
fn sha512_max_length() {
    let prk = vec![0x01u8; 64];
    let okm = hkdf_expand(&prk, &[], 255 * 64, HashAlgorithm::Sha512).unwrap();
    assert_eq!(okm.len(), 16320);
}

#[test]
fn sha512_exceeds_max() {
    let prk = vec![0x01u8; 64];
    let result = hkdf_expand(&prk, &[], 255 * 64 + 1, HashAlgorithm::Sha512);
    assert!(matches!(result, Err(HkdfError::OutputTooLong { .. })));
}

#[test]
fn different_info_different_okm() {
    let prk = vec![0x01u8; 32];
    let okm1 = hkdf_expand(&prk, b"purpose-a", 32, HashAlgorithm::Sha256).unwrap();
    let okm2 = hkdf_expand(&prk, b"purpose-b", 32, HashAlgorithm::Sha256).unwrap();
    assert_ne!(okm1, okm2);
}

#[test]
fn different_salt_different_prk() {
    let ikm = vec![0x01u8; 32];
    let prk1 = hkdf_extract(b"salt-1", &ikm, HashAlgorithm::Sha256);
    let prk2 = hkdf_extract(b"salt-2", &ikm, HashAlgorithm::Sha256);
    assert_ne!(prk1, prk2);
}

#[test]
fn deterministic() {
    let okm1 = hkdf(b"salt", b"ikm", b"info", 42, HashAlgorithm::Sha256).unwrap();
    let okm2 = hkdf(b"salt", b"ikm", b"info", 42, HashAlgorithm::Sha256).unwrap();
    assert_eq!(okm1, okm2);
}

#[test]
fn round_trip_extract_expand() {
    let salt = b"my-salt";
    let ikm = b"my-input-keying-material";
    let info = b"my-context";
    let length = 48;

    let combined = hkdf(salt, ikm, info, length, HashAlgorithm::Sha256).unwrap();
    let prk = hkdf_extract(salt, ikm, HashAlgorithm::Sha256);
    let manual = hkdf_expand(&prk, info, length, HashAlgorithm::Sha256).unwrap();
    assert_eq!(combined, manual);
}

#[test]
fn error_display() {
    let err = HkdfError::OutputTooLong {
        requested: 9000,
        maximum: 8160,
    };
    assert!(err.to_string().contains("9000"));
    assert!(err.to_string().contains("8160"));

    let err = HkdfError::OutputTooShort;
    assert!(err.to_string().contains("positive"));

    let err = HkdfError::InputTooLong;
    assert!(err.to_string().contains("length bound"));

    let err = HkdfError::PrfRejectedKey;
    assert!(err.to_string().contains("rejected its key"));
}

// ═══════════════════════════════════════════════════════════════════════
// BLAKE2b-keyed HKDF — structural / round-trip tests
//
// No official RFC test vectors exist for BLAKE2b-HKDF because this
// construction is specific to this library (it uses BLAKE2b's native
// keyed mode rather than HMAC-BLAKE2b).  We validate structural
// properties instead: correct length, determinism, domain separation
// via info strings, and consistency of combined vs. manual two-step call.
// ═══════════════════════════════════════════════════════════════════════

#[test]
fn blake2b_extract_returns_32_bytes() {
    let salt = b"signal-salt";
    let ikm  = b"shared-secret-from-ecdh";
    let prk  = hkdf_extract(salt, ikm, HashAlgorithm::Blake2b);
    assert_eq!(prk.len(), 32, "BLAKE2b PRK must be exactly 32 bytes");
}

#[test]
fn blake2b_expand_correct_length() {
    let prk = vec![0x42u8; 32];
    for len in [1, 16, 32, 64, 128] {
        let okm = hkdf_expand(&prk, b"info", len, HashAlgorithm::Blake2b).unwrap();
        assert_eq!(okm.len(), len, "expected {len} bytes from expand");
    }
}

#[test]
fn blake2b_deterministic() {
    let okm1 = hkdf(b"salt", b"ikm", b"info", 32, HashAlgorithm::Blake2b).unwrap();
    let okm2 = hkdf(b"salt", b"ikm", b"info", 32, HashAlgorithm::Blake2b).unwrap();
    assert_eq!(okm1, okm2, "HKDF must be deterministic");
}

#[test]
fn blake2b_info_provides_domain_separation() {
    let prk  = vec![0x01u8; 32];
    let okm1 = hkdf_expand(&prk, b"x3dh-root-key",    32, HashAlgorithm::Blake2b).unwrap();
    let okm2 = hkdf_expand(&prk, b"double-ratchet-ck", 32, HashAlgorithm::Blake2b).unwrap();
    assert_ne!(okm1, okm2, "different info strings must yield different OKM");
}

#[test]
fn blake2b_different_salts_different_prk() {
    let ikm  = b"same-ikm";
    let prk1 = hkdf_extract(b"salt-alice", ikm, HashAlgorithm::Blake2b);
    let prk2 = hkdf_extract(b"salt-bob",   ikm, HashAlgorithm::Blake2b);
    assert_ne!(prk1, prk2);
}

#[test]
fn blake2b_empty_salt_uses_zero_key() {
    // An empty salt must not panic; it falls through to the zero-key path.
    let prk = hkdf_extract(&[], b"ikm", HashAlgorithm::Blake2b);
    assert_eq!(prk.len(), 32);
}

#[test]
fn blake2b_combined_equals_manual_two_step() {
    let salt   = b"session-salt";
    let ikm    = b"dh-output-bytes";
    let info   = b"coding_adventures_x3dh_v1";
    let length = 48;

    let combined = hkdf(salt, ikm, info, length, HashAlgorithm::Blake2b).unwrap();
    let prk      = hkdf_extract(salt, ikm, HashAlgorithm::Blake2b);
    let manual   = hkdf_expand(&prk, info, length, HashAlgorithm::Blake2b).unwrap();
    assert_eq!(combined, manual);
}

#[test]
fn blake2b_max_output() {
    let prk = vec![0x01u8; 32];
    let okm = hkdf_expand(&prk, &[], 255 * 32, HashAlgorithm::Blake2b).unwrap();
    assert_eq!(okm.len(), 255 * 32);
}

#[test]
fn blake2b_exceeds_max_output() {
    let prk    = vec![0x01u8; 32];
    let result = hkdf_expand(&prk, &[], 255 * 32 + 1, HashAlgorithm::Blake2b);
    assert!(matches!(result, Err(HkdfError::OutputTooLong { .. })));
}

#[test]
fn blake2b_output_differs_from_sha256_for_same_inputs() {
    // Sanity check: the algorithm selection actually matters.
    let salt = b"salt";
    let ikm  = b"ikm";
    let info = b"info";
    let sha  = hkdf(salt, ikm, info, 32, HashAlgorithm::Sha256).unwrap();
    let b2   = hkdf(salt, ikm, info, 32, HashAlgorithm::Blake2b).unwrap();
    assert_ne!(sha, b2, "SHA-256 and BLAKE2b HKDF must produce different output");
}
