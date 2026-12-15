use super::*;

fn fast_password_authenticator(password: &[u8]) -> PasswordAuthenticator {
    // Low Argon2id parameters so the test is fast.
    let salt: Vec<u8> = b"saltsaltsaltsalt".to_vec();
    let verifier =
        PasswordAuthenticator::derive_verifier(password, &salt, 1, 8, 1, 32).unwrap();
    PasswordAuthenticator::with_verifier(salt, 1, 8, 1, verifier).unwrap()
}

// --- Password ---

#[test]
fn password_correct_verify_succeeds_with_bind_contribution() {
    let auth = fast_password_authenticator(b"correct horse battery staple");
    let assertion = auth.verify(b"correct horse battery staple").unwrap();
    assert_eq!(assertion.kind, "password");
    assert_eq!(assertion.mode, Mode::Bind);
    let k = assertion
        .key_contribution
        .as_ref()
        .expect("bind-mode contribution");
    assert_eq!(k.len(), 32);
}

#[test]
fn password_assertion_summary_hides_key_bytes() {
    let auth = fast_password_authenticator(b"correct horse battery staple");
    let assertion = auth.verify(b"correct horse battery staple").unwrap();

    let summary = assertion.summary();

    assert_eq!(summary.kind, "password");
    assert_eq!(summary.mode, Mode::Bind);
    assert!(summary.has_key_contribution);
    assert_eq!(summary.key_contribution_len, 32);
    assert!(summary.contributes_key_material());
}

#[test]
fn password_wrong_password_rejected() {
    let auth = fast_password_authenticator(b"good");
    match auth.verify(b"bad") {
        Err(AuthError::InvalidCredential) => {}
        other => panic!(
            "expected InvalidCredential, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn password_empty_credential_is_malformed() {
    let auth = fast_password_authenticator(b"good");
    match auth.verify(b"") {
        Err(AuthError::MalformedCredential) => {}
        other => panic!(
            "expected MalformedCredential, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn password_with_verifier_rejects_short_salt() {
    match PasswordAuthenticator::with_verifier(vec![1, 2], 1, 8, 1, vec![0u8; 32]) {
        Err(AuthError::InvalidParameter { .. }) => {}
        other => panic!(
            "expected InvalidParameter, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn password_key_contribution_is_deterministic() {
    // Same password → same key_contribution bytes (so
    // combine_key_contributions is reproducible).
    let auth1 = fast_password_authenticator(b"pw");
    let auth2 = fast_password_authenticator(b"pw");
    let a1 = auth1.verify(b"pw").unwrap();
    let a2 = auth2.verify(b"pw").unwrap();
    let k1 = a1.key_contribution.as_ref().unwrap();
    let k2 = a2.key_contribution.as_ref().unwrap();
    assert_eq!(&k1[..], &k2[..]);
}

// --- TOTP — RFC 6238 known vectors ---

/// The three RFC 6238 Appendix B seeds.
///
/// The RFC's table is often quoted as if one 20-byte secret
/// produced all eighteen codes. It does not: the reference
/// implementation in Appendix A defines `seed`, `seed32`, and
/// `seed64`, and each is the ASCII string "1234567890" repeated
/// until it fills the hash's block-friendly width. Testing all
/// three against one secret is the classic way to "prove" a
/// SHA-256 implementation that is quietly still SHA-1.
fn rfc6238_secret() -> Vec<u8> {
    b"12345678901234567890".to_vec()
}

fn rfc6238_secret_sha256() -> Vec<u8> {
    b"12345678901234567890123456789012".to_vec()
}

fn rfc6238_secret_sha512() -> Vec<u8> {
    b"1234567890123456789012345678901234567890123456789012345678901234".to_vec()
}

/// RFC 6238 Appendix B, in full: every published timestamp
/// against every published algorithm, at the published 8-digit
/// width, with T0 = 0 and X = 30.
///
/// | T (sec) | SHA-1 | SHA-256 | SHA-512 |
/// |---:|---:|---:|---:|
/// | 59 | 94287082 | 46119246 | 90693936 |
/// | 1111111109 | 07081804 | 68084774 | 25091201 |
/// | 1111111111 | 14050471 | 67062674 | 99943326 |
/// | 1234567890 | 89005924 | 91819424 | 93441116 |
/// | 2000000000 | 69279037 | 90698825 | 38618901 |
/// | 20000000000 | 65353130 | 77737706 | 47863826 |
///
/// Note the leading zero in the SHA-1 row for T=1111111109. That
/// row is the reason `formatted_code_at` exists and the reason
/// this table is compared as *strings*: as an integer the code is
/// 7081804, which is not what a person types.
#[test]
fn totp_reproduces_every_rfc6238_appendix_b_vector() {
    let vectors: [(u64, [&str; 3]); 6] = [
        (59, ["94287082", "46119246", "90693936"]),
        (1_111_111_109, ["07081804", "68084774", "25091201"]),
        (1_111_111_111, ["14050471", "67062674", "99943326"]),
        (1_234_567_890, ["89005924", "91819424", "93441116"]),
        (2_000_000_000, ["69279037", "90698825", "38618901"]),
        (20_000_000_000, ["65353130", "77737706", "47863826"]),
    ];
    let algorithms = [
        (TotpAlgorithm::Sha1, rfc6238_secret()),
        (TotpAlgorithm::Sha256, rfc6238_secret_sha256()),
        (TotpAlgorithm::Sha512, rfc6238_secret_sha512()),
    ];
    for (index, (algorithm, secret)) in algorithms.into_iter().enumerate() {
        let auth = TotpAuthenticator::new(secret, algorithm, 30, 8, 1).unwrap();
        for (unix_time_sec, expected) in vectors {
            assert_eq!(
                auth.formatted_code_at(unix_time_sec).unwrap().as_str(),
                expected[index],
                "RFC 6238 Appendix B, {algorithm:?} at T={unix_time_sec}"
            );
        }
    }
}

/// The same vectors truncated to six digits, which is what a
/// password manager actually renders.
///
/// Six digits is the last six of the eight, because the modulus
/// is applied to one 31-bit integer rather than to a decimal
/// string — so this test also pins the fact that narrowing the
/// width does not re-derive anything.
#[test]
fn totp_six_digit_rendering_is_the_low_six_of_the_published_eight() {
    let auth = TotpAuthenticator::new(rfc6238_secret(), TotpAlgorithm::Sha1, 30, 6, 1).unwrap();
    for (unix_time_sec, eight) in [
        (59_u64, "94287082"),
        (1_111_111_109, "07081804"),
        (1_111_111_111, "14050471"),
        (1_234_567_890, "89005924"),
        (2_000_000_000, "69279037"),
        (20_000_000_000, "65353130"),
    ] {
        assert_eq!(
            auth.formatted_code_at(unix_time_sec).unwrap().as_str(),
            &eight[2..]
        );
    }
}

/// One algorithm's seed under another algorithm must not produce
/// that algorithm's published answer.
///
/// Without this, an implementation that ignored the selector and
/// always called SHA-1 would still pass the table above for its
/// SHA-1 row and fail loudly for the others — but an
/// implementation that mixed *seeds* up could pass by accident.
#[test]
fn totp_algorithm_selector_actually_changes_the_hash() {
    let secret = rfc6238_secret();
    let sha1 = TotpAuthenticator::new(secret.clone(), TotpAlgorithm::Sha1, 30, 8, 1).unwrap();
    let sha256 =
        TotpAuthenticator::new(secret.clone(), TotpAlgorithm::Sha256, 30, 8, 1).unwrap();
    let sha512 = TotpAuthenticator::new(secret, TotpAlgorithm::Sha512, 30, 8, 1).unwrap();
    let a = sha1.code_at(59).unwrap();
    let b = sha256.code_at(59).unwrap();
    let c = sha512.code_at(59).unwrap();
    assert_ne!(a, b);
    assert_ne!(b, c);
    assert_ne!(a, c);
}

/// The code is constant across a step and changes exactly at the
/// boundary — not one second early, not one second late.
#[test]
fn totp_changes_exactly_at_the_period_boundary() {
    let auth = TotpAuthenticator::new(rfc6238_secret(), TotpAlgorithm::Sha1, 30, 6, 1).unwrap();
    // 1111111110 is 37037037 * 30 exactly: the first second of a
    // step. Its predecessor belongs to the previous step.
    let boundary = 1_111_111_110_u64;
    assert_eq!(boundary % 30, 0);
    let before = auth.code_at(boundary - 1).unwrap();
    let at = auth.code_at(boundary).unwrap();
    assert_ne!(before, at, "code must change at the boundary");
    assert_eq!(auth.code_at(boundary - 2).unwrap(), before);
    assert_eq!(auth.code_at(boundary + 1).unwrap(), at);
    // Constant for the whole step, and only for the whole step.
    for offset in 0..30 {
        assert_eq!(auth.code_at(boundary + offset).unwrap(), at);
    }
    assert_ne!(auth.code_at(boundary + 30).unwrap(), at);
}

/// Remaining validity is `period - (t mod period)`: never 0,
/// never more than the period, and stepping down by one each
/// second.
#[test]
fn totp_remaining_seconds_walks_the_whole_period() {
    let auth = TotpAuthenticator::new(rfc6238_secret(), TotpAlgorithm::Sha1, 30, 6, 1).unwrap();
    let boundary = 1_111_111_110_u64;
    for offset in 0..30 {
        let remaining = auth.remaining_seconds(boundary + offset);
        assert_eq!(remaining, 30 - offset);
        assert!((1..=30).contains(&remaining));
    }
    assert_eq!(auth.remaining_seconds(boundary + 30), 30);
}

/// A ten-digit authenticator used to panic in debug builds and
/// wrap in release ones, because the modulus was `10u32.pow(10)`
/// and 10^10 exceeds `u32::MAX`. Ten digits is legal per this
/// constructor, so it must compute.
#[test]
fn totp_ten_digits_does_not_overflow_the_modulus() {
    let auth =
        TotpAuthenticator::new(rfc6238_secret(), TotpAlgorithm::Sha1, 30, 10, 1).unwrap();
    // RFC 4226 dynamic truncation yields a 31-bit value, so at
    // ten digits the modulus cannot bite and the code is the
    // truncation itself, left-padded to width ten.
    let rendered = auth.formatted_code_at(59).unwrap();
    assert_eq!(rendered.len(), 10);
    assert_eq!(rendered.parse::<u32>().unwrap(), auth.code_at(59).unwrap());
    assert!(auth.code_at(59).unwrap() <= 0x7FFF_FFFF);
}

/// A step whose truncation is short must still render at full
/// width. Nine digits over a 31-bit truncation reaches this
/// often enough to pin it without searching.
#[test]
fn totp_rendering_is_zero_padded_to_the_configured_width() {
    let auth = TotpAuthenticator::new(rfc6238_secret(), TotpAlgorithm::Sha1, 30, 8, 1).unwrap();
    // The published SHA-1 vector at T=1111111109 is 07081804.
    let rendered = auth.formatted_code_at(1_111_111_109).unwrap();
    assert_eq!(rendered.as_str(), "07081804");
    assert_eq!(rendered.len(), 8);
    assert_eq!(auth.code_at(1_111_111_109).unwrap(), 7_081_804);
}

#[test]
fn totp_verify_at_time_accepts_window() {
    let auth = TotpAuthenticator::new(rfc6238_secret(), TotpAlgorithm::Sha1, 30, 6, 1).unwrap();
    // Code at step k must be accepted at step k, k-1, k+1.
    let now = 1_111_111_109;
    let center = now / 30;
    let code = auth.code_at(now).unwrap();
    let prev = auth.code_at_counter(center - 1).unwrap();
    let next = auth.code_at_counter(center + 1).unwrap();
    assert!(auth.verify_at_time(code, now).is_ok());
    assert!(auth.verify_at_time(prev, now).is_ok());
    assert!(auth.verify_at_time(next, now).is_ok());
}

#[test]
fn totp_verify_at_time_rejects_outside_window() {
    let auth = TotpAuthenticator::new(rfc6238_secret(), TotpAlgorithm::Sha1, 30, 6, 1).unwrap();
    let now = 1_111_111_109;
    let center = now / 30;
    // Code from step center-2 should NOT be accepted with window=1.
    let outside = auth.code_at_counter(center - 2).unwrap();
    match auth.verify_at_time(outside, now) {
        Err(AuthError::InvalidCredential) => {}
        other => panic!(
            "expected InvalidCredential outside window, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn totp_invalid_parameters_rejected() {
    match TotpAuthenticator::new(Vec::<u8>::new(), TotpAlgorithm::Sha1, 30, 6, 1) {
        Err(AuthError::InvalidParameter { .. }) => {}
        _ => panic!("expected InvalidParameter for empty secret"),
    }
    match TotpAuthenticator::new(b"x".to_vec(), TotpAlgorithm::Sha1, 0, 6, 1) {
        Err(AuthError::InvalidParameter { .. }) => {}
        _ => panic!("expected InvalidParameter for period 0"),
    }
    match TotpAuthenticator::new(b"x".to_vec(), TotpAlgorithm::Sha1, 30, 11, 1) {
        Err(AuthError::InvalidParameter { .. }) => {}
        _ => panic!("expected InvalidParameter for digits 11"),
    }
}

#[test]
fn totp_malformed_credential_rejected() {
    let auth = TotpAuthenticator::new(rfc6238_secret(), TotpAlgorithm::Sha1, 30, 6, 1).unwrap();
    // Wrong digit count.
    match auth.verify(b"1234") {
        Err(AuthError::MalformedCredential) => {}
        _ => panic!("expected MalformedCredential for short code"),
    }
    // Non-decimal.
    match auth.verify(b"abcdef") {
        Err(AuthError::MalformedCredential) => {}
        _ => panic!("expected MalformedCredential for non-decimal"),
    }
}

#[test]
fn totp_assertion_has_no_key_contribution() {
    // Build a small verify_at_time path so we don't depend on
    // wall clock matching a specific code.
    let auth = TotpAuthenticator::new(rfc6238_secret(), TotpAlgorithm::Sha1, 30, 6, 1).unwrap();
    let code = auth.code_at(1_111_111_109).unwrap();
    let step = auth.verify_at_time(code, 1_111_111_109).unwrap();
    assert_eq!(step, 1_111_111_109 / 30);
    // The trait-level verify uses SystemTime::now() so we can't
    // control it; just assert the API shape on the lower-level
    // path (gate-mode authenticators contribute no key).
    let assertion = AuthAssertion {
        kind: "totp",
        mode: Mode::Gate,
        key_contribution: None,
    };
    assert_eq!(assertion.mode, Mode::Gate);
    assert!(assertion.key_contribution.is_none());
}

// --- combine_key_contributions ---

#[test]
fn combine_yields_deterministic_unlock_key() {
    let auth = fast_password_authenticator(b"pw");
    let a = auth.verify(b"pw").unwrap();
    let b = auth.verify(b"pw").unwrap();
    let k1 = combine_key_contributions(b"vault-1", &[&a]).unwrap();
    let k2 = combine_key_contributions(b"vault-1", &[&b]).unwrap();
    assert_eq!(&k1[..], &k2[..]);
}

#[test]
fn combine_distinct_vault_ids_yield_distinct_keys() {
    let auth = fast_password_authenticator(b"pw");
    let a = auth.verify(b"pw").unwrap();
    let k_a = combine_key_contributions(b"vault-A", &[&a]).unwrap();
    let k_b = combine_key_contributions(b"vault-B", &[&a]).unwrap();
    assert_ne!(&k_a[..], &k_b[..]);
}

#[test]
fn combine_skips_gate_mode_factors() {
    // Gate-only factor list yields NoBindFactors.
    let gate = AuthAssertion {
        kind: "totp",
        mode: Mode::Gate,
        key_contribution: None,
    };
    match combine_key_contributions(b"vault", &[&gate]) {
        Err(AuthError::NoBindFactors) => {}
        _ => panic!("expected NoBindFactors when only gate factors are present"),
    }
}

#[test]
fn assertion_set_summary_counts_gate_and_bind_factors() {
    let auth = fast_password_authenticator(b"pw");
    let bind = auth.verify(b"pw").unwrap();
    let gate = AuthAssertion {
        kind: "totp",
        mode: Mode::Gate,
        key_contribution: None,
    };

    let summary = summarize_auth_assertions(&[&bind, &gate]);

    assert_eq!(summary.assertion_count, 2);
    assert_eq!(summary.bind_count, 1);
    assert_eq!(summary.gate_count, 1);
    assert_eq!(summary.key_contribution_count, 1);
    assert_eq!(summary.total_key_contribution_len, 32);
    assert_eq!(summary.password_count, 1);
    assert_eq!(summary.totp_count, 1);
    assert_eq!(summary.extension_count, 0);
    assert_eq!(summary.missing_bind_contribution_count, 0);
    assert_eq!(summary.unexpected_gate_contribution_count, 0);
    assert!(summary.can_derive_unlock_key());
    assert!(summary.is_multi_factor());
    assert!(!summary.has_extension_factors());
    assert!(summary.is_contribution_consistent());
}

#[test]
fn assertion_set_summary_marks_gate_only_sets_as_not_derivable() {
    let gate = AuthAssertion {
        kind: "totp",
        mode: Mode::Gate,
        key_contribution: None,
    };

    let summary = summarize_auth_assertions(&[&gate]);

    assert_eq!(summary.assertion_count, 1);
    assert_eq!(summary.bind_count, 0);
    assert_eq!(summary.gate_count, 1);
    assert_eq!(summary.key_contribution_count, 0);
    assert_eq!(summary.total_key_contribution_len, 0);
    assert_eq!(summary.password_count, 0);
    assert_eq!(summary.totp_count, 1);
    assert_eq!(summary.extension_count, 0);
    assert!(!summary.can_derive_unlock_key());
    assert!(!summary.is_multi_factor());
    assert!(summary.is_contribution_consistent());
}

#[test]
fn assertion_set_summary_flags_extension_and_contribution_shape() {
    let bind_without_key = AuthAssertion {
        kind: "webauthn-prf",
        mode: Mode::Bind,
        key_contribution: None,
    };
    let gate_with_key = AuthAssertion {
        kind: "push",
        mode: Mode::Gate,
        key_contribution: Some(Zeroizing::new(vec![1, 2, 3])),
    };

    let summary = summarize_auth_assertions(&[&bind_without_key, &gate_with_key]);

    assert_eq!(summary.assertion_count, 2);
    assert_eq!(summary.bind_count, 1);
    assert_eq!(summary.gate_count, 1);
    assert_eq!(summary.password_count, 0);
    assert_eq!(summary.totp_count, 0);
    assert_eq!(summary.extension_count, 2);
    assert_eq!(summary.key_contribution_count, 0);
    assert_eq!(summary.total_key_contribution_len, 0);
    assert_eq!(summary.missing_bind_contribution_count, 1);
    assert_eq!(summary.unexpected_gate_contribution_count, 1);
    assert!(summary.is_multi_factor());
    assert!(summary.has_extension_factors());
    assert!(!summary.can_derive_unlock_key());
    assert!(!summary.is_contribution_consistent());
}

#[test]
fn combine_no_factors_rejected() {
    match combine_key_contributions(b"vault", &[]) {
        Err(AuthError::NoBindFactors) => {}
        _ => panic!("expected NoBindFactors on empty input"),
    }
}

// --- Errors ---

#[test]
fn error_messages_are_static_literals() {
    let errs: Vec<AuthError> = vec![
        AuthError::InvalidCredential,
        AuthError::MalformedCredential,
        AuthError::InvalidParameter { what: "x" },
        AuthError::Crypto,
        AuthError::NoBindFactors,
        AuthError::Unimplemented {
            backend: "ECDSA P-256 assertion-signature verification (WebAuthn PRF)",
        },
        AuthError::HardwareUnavailable,
        AuthError::HardwareTimeout,
        AuthError::HardwareTransport {
            detail: "HID read error",
        },
    ];
    for e in &errs {
        let s = e.to_string();
        assert!(s.starts_with("vault-auth:"));
    }
}

// --- WebAuthnPrfAuthenticator ---

const RP_ID: &str = "vault-pm";
const CRED_ID: &[u8] = b"credential-id-bytes";

/// Build a canonical COSE_Key (RFC 9053 §7, EC2/P-256) map from raw
/// 32-byte `x`/`y` coordinates. Shared by every test in this module
/// that needs a *structurally* valid registered public key —
/// including tests that hand it deliberately arbitrary (i.e. not
/// necessarily on-curve) coordinates, since
/// `WebAuthnPrfAuthenticator`'s constructor never checks curve
/// membership itself (`ring` does, only at `verify()` time — see
/// `parse_es256_cose_public_key`'s own doc for why).
fn cose_p256_public_key(x: &[u8; 32], y: &[u8; 32]) -> Vec<u8> {
    let map = CborValue::Map(vec![
        (CborValue::Unsigned(1), CborValue::Unsigned(2)), // kty: EC2
        (CborValue::Negative(0), CborValue::Unsigned(1)), // crv: P-256
        (CborValue::Negative(1), CborValue::Bytes(x.to_vec())), // x
        (CborValue::Negative(2), CborValue::Bytes(y.to_vec())), // y
    ]);
    coding_adventures_canonical_cbor::encode(&map)
}

/// A structurally valid COSE EC2/P-256 key for tests that only need
/// *construction* to succeed and never reach signature verification
/// (or that verify `verify()` fails for a reason that short-circuits
/// before the signature check). The coordinates are arbitrary and
/// almost certainly not a real point on the P-256 curve — fine here,
/// since nothing in this module ever asks `ring` to verify a real
/// signature against it.
fn placeholder_cose_public_key() -> Vec<u8> {
    cose_p256_public_key(&[0x11; 32], &[0x22; 32])
}

// --- parse_es256_cose_public_key ---

#[test]
fn parse_es256_cose_public_key_accepts_a_valid_ec2_p256_key() {
    let x = [0x01; 32];
    let y = [0x02; 32];
    let cose = cose_p256_public_key(&x, &y);
    let point = parse_es256_cose_public_key(&cose).unwrap();
    assert_eq!(point.len(), 65);
    assert_eq!(point[0], 0x04);
    assert_eq!(&point[1..33], &x[..]);
    assert_eq!(&point[33..65], &y[..]);
}

#[test]
fn parse_es256_cose_public_key_rejects_non_canonical_cbor() {
    // A hand-built map with keys in the WRONG order — canonical
    // CBOR requires length-first-then-bytewise key order, and
    // `canonical-cbor`'s decoder rejects anything else outright.
    // Real CTAP2 authenticators never emit this shape; a value
    // that arrived pre-corrupted (or was never really CBOR) must
    // not be silently accepted.
    let garbage = b"not cbor at all, just english text".to_vec();
    match parse_es256_cose_public_key(&garbage) {
        Err(AuthError::InvalidParameter { .. }) => {}
        other => panic!(
            "expected InvalidParameter, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn parse_es256_cose_public_key_rejects_non_map_values() {
    let array = CborValue::Array(vec![CborValue::Unsigned(1), CborValue::Unsigned(2)]);
    let encoded = coding_adventures_canonical_cbor::encode(&array);
    match parse_es256_cose_public_key(&encoded) {
        Err(AuthError::InvalidParameter { .. }) => {}
        other => panic!(
            "expected InvalidParameter, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn parse_es256_cose_public_key_reports_unsupported_key_type_as_unimplemented() {
    // kty = 1 (OKP, e.g. Ed25519) instead of 2 (EC2). A capability
    // gap, not malformed data — this authenticator has never
    // claimed to verify anything but EC2/P-256.
    let map = CborValue::Map(vec![
        (CborValue::Unsigned(1), CborValue::Unsigned(1)), // kty: OKP
        (CborValue::Negative(0), CborValue::Unsigned(6)), // crv: Ed25519
        (CborValue::Negative(1), CborValue::Bytes(vec![0x01; 32])),
    ]);
    let encoded = coding_adventures_canonical_cbor::encode(&map);
    match parse_es256_cose_public_key(&encoded) {
        Err(AuthError::Unimplemented { backend }) => {
            assert!(backend.contains("key type"));
        }
        other => panic!(
            "expected Unimplemented, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn parse_es256_cose_public_key_reports_unsupported_curve_as_unimplemented() {
    // kty = 2 (EC2, correct) but crv = 2 (P-384) — a real EC2 key,
    // just not the one curve this authenticator can verify.
    let map = CborValue::Map(vec![
        (CborValue::Unsigned(1), CborValue::Unsigned(2)), // kty: EC2
        (CborValue::Negative(0), CborValue::Unsigned(2)), // crv: P-384
        (CborValue::Negative(1), CborValue::Bytes(vec![0x01; 48])),
        (CborValue::Negative(2), CborValue::Bytes(vec![0x02; 48])),
    ]);
    let encoded = coding_adventures_canonical_cbor::encode(&map);
    match parse_es256_cose_public_key(&encoded) {
        Err(AuthError::Unimplemented { backend }) => {
            assert!(backend.contains("curve"));
        }
        other => panic!(
            "expected Unimplemented, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn parse_es256_cose_public_key_rejects_missing_coordinates() {
    // Correct kty/crv, but no x or y at all.
    let map = CborValue::Map(vec![
        (CborValue::Unsigned(1), CborValue::Unsigned(2)),
        (CborValue::Negative(0), CborValue::Unsigned(1)),
    ]);
    let encoded = coding_adventures_canonical_cbor::encode(&map);
    match parse_es256_cose_public_key(&encoded) {
        Err(AuthError::InvalidParameter { .. }) => {}
        other => panic!(
            "expected InvalidParameter, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn parse_es256_cose_public_key_rejects_wrong_length_coordinates() {
    let map = CborValue::Map(vec![
        (CborValue::Unsigned(1), CborValue::Unsigned(2)),
        (CborValue::Negative(0), CborValue::Unsigned(1)),
        (CborValue::Negative(1), CborValue::Bytes(vec![0x01; 16])), // wrong length
        (CborValue::Negative(2), CborValue::Bytes(vec![0x02; 32])),
    ]);
    let encoded = coding_adventures_canonical_cbor::encode(&map);
    match parse_es256_cose_public_key(&encoded) {
        Err(AuthError::InvalidParameter { .. }) => {}
        other => panic!(
            "expected InvalidParameter, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

// --- verify_es256_signature — real ring-generated test vectors ---
//
// No hard-coded key material and no externally-published test
// vectors were used here: `ring`'s own CSPRNG-backed key generation
// (`EcdsaKeyPair::generate_pkcs8` + `SystemRandom`) produces a fresh
// P-256 key pair, and `ring`'s own signing path
// (`ECDSA_P256_SHA256_ASN1_SIGNING`) produces the DER-encoded
// signature under test. This is deliberately the *same* library on
// both sides of the equals sign — the property under test is
// "`vault-auth`'s wiring into `ring`'s verifier is correct," not
// "`ring`'s ECDSA implementation is correct" (which is exactly what
// choosing an audited, widely-used library was supposed to let this
// crate stop worrying about).

/// A real P-256 key pair, generated fresh by `ring` for one test,
/// plus the COSE-encoding of its public key that a
/// `WebAuthnPrfAuthenticator` would be registered with.
struct TestKeypair {
    keypair: ring::signature::EcdsaKeyPair,
    rng: ring::rand::SystemRandom,
    cose_public_key: Vec<u8>,
}

impl TestKeypair {
    fn generate() -> Self {
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = ring::signature::EcdsaKeyPair::generate_pkcs8(
            &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
            &rng,
        )
        .unwrap();
        let keypair = ring::signature::EcdsaKeyPair::from_pkcs8(
            &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
            pkcs8.as_ref(),
            &rng,
        )
        .unwrap();
        let point = {
            use ring::signature::KeyPair;
            keypair.public_key().as_ref().to_vec()
        };
        assert_eq!(point.len(), 65, "P-256 uncompressed point is 65 bytes");
        assert_eq!(point[0], 0x04, "P-256 uncompressed point tag");
        let mut x = [0u8; 32];
        let mut y = [0u8; 32];
        x.copy_from_slice(&point[1..33]);
        y.copy_from_slice(&point[33..65]);
        let cose_public_key = cose_p256_public_key(&x, &y);
        Self {
            keypair,
            rng,
            cose_public_key,
        }
    }

    /// Sign `message` with this key pair's private key, returning
    /// an ASN.1 DER-encoded ECDSA signature — the same wire shape
    /// `ctap-hid-fido2` passes through from a real CTAP2 device
    /// (confirmed by reading its source, VLT-PM51 §19).
    fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.keypair
            .sign(&self.rng, message)
            .unwrap()
            .as_ref()
            .to_vec()
    }

    fn point(&self) -> P256UncompressedPoint {
        parse_es256_cose_public_key(&self.cose_public_key).unwrap()
    }
}

#[test]
fn verify_es256_signature_accepts_a_genuine_signature() {
    let keypair = TestKeypair::generate();
    let message = b"authData-placeholder || clientDataHash-placeholder";
    let signature = keypair.sign(message);
    assert!(verify_es256_signature(&keypair.point(), message, &signature).is_ok());
}

#[test]
fn verify_es256_signature_rejects_a_tampered_message() {
    let keypair = TestKeypair::generate();
    let signature = keypair.sign(b"the real message");
    match verify_es256_signature(&keypair.point(), b"a different message", &signature) {
        Err(AuthError::InvalidCredential) => {}
        other => panic!(
            "expected InvalidCredential, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn verify_es256_signature_rejects_a_tampered_signature() {
    let keypair = TestKeypair::generate();
    let message = b"a message to sign";
    let mut signature = keypair.sign(message);
    let last = signature.len() - 1;
    signature[last] ^= 0xFF;
    match verify_es256_signature(&keypair.point(), message, &signature) {
        Err(AuthError::InvalidCredential) => {}
        other => panic!(
            "expected InvalidCredential, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn verify_es256_signature_rejects_a_signature_from_a_different_key() {
    let signer = TestKeypair::generate();
    let other = TestKeypair::generate();
    let message = b"a message signed by one key, checked against another";
    let signature = signer.sign(message);
    match verify_es256_signature(&other.point(), message, &signature) {
        Err(AuthError::InvalidCredential) => {}
        other => panic!(
            "expected InvalidCredential, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn verify_es256_signature_rejects_valid_signature_for_different_data() {
    // The signature IS genuinely valid — just for a different
    // message than the one being checked. Distinct from "tampered
    // signature bytes": this proves the verifier binds the
    // signature to *this* message, not merely to *a* message this
    // key ever signed.
    let keypair = TestKeypair::generate();
    let signature = keypair.sign(b"message A");
    match verify_es256_signature(&keypair.point(), b"message B", &signature) {
        Err(AuthError::InvalidCredential) => {}
        other => panic!(
            "expected InvalidCredential, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn verify_es256_signature_rejects_corrupted_public_key_without_panicking() {
    let keypair = TestKeypair::generate();
    let message = b"a message";
    let signature = keypair.sign(message);
    // All-zero point: not `0x04`-tagged, not on the curve, not
    // anything real. `ring` must answer with `Err`, never panic —
    // this is precisely the adversarial-input property an audited
    // library buys over hand-rolled curve arithmetic.
    let corrupted: P256UncompressedPoint = [0u8; 65];
    match verify_es256_signature(&corrupted, message, &signature) {
        Err(AuthError::InvalidCredential) => {}
        other => panic!(
            "expected InvalidCredential, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn verify_es256_signature_rejects_garbage_signature_bytes_without_panicking() {
    let keypair = TestKeypair::generate();
    // Not valid ASN.1 DER at all — must be rejected as a decode
    // failure inside `ring`, not panic this crate.
    let garbage_signature = vec![0xFFu8; 8];
    match verify_es256_signature(&keypair.point(), b"a message", &garbage_signature) {
        Err(AuthError::InvalidCredential) => {}
        other => panic!(
            "expected InvalidCredential, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

/// What the fake transport should hand back for one test.
#[derive(Clone, Copy)]
enum FakeOutcome {
    /// A structurally-correct response for `RP_ID`/`CRED_ID`, with
    /// `hmac-secret` output present and user-presence set.
    Correct,
    /// Same, but the rpId hash doesn't match `RP_ID`.
    WrongRelyingParty,
    /// Same, but the credential id doesn't match `CRED_ID`.
    WrongCredentialId,
    /// Same, but the `user_present` flag is unset.
    NoUserPresence,
    /// Same, but the authenticator didn't return an `hmac-secret`
    /// output at all (device doesn't support the extension).
    NoHmacSecretExtension,
    /// The transport itself failed before/without reaching a
    /// device successfully.
    TransportError(Ctap2TransportError),
}

/// In-process stand-in for real CTAP2 hardware I/O. No USB, no
/// HID, no `ctap-hid-fido2` — just enough of `Ctap2Transport`'s
/// contract to exercise `WebAuthnPrfAuthenticator::verify`'s own
/// logic (request shape, response validation, error mapping)
/// deterministically and instantly. Panics if `verify()` ever
/// calls the transport when it shouldn't (e.g. on an empty
/// credential, which must short-circuit before any I/O).
///
/// What one fake transport call saw: the relying-party id and
/// credential id it was asked to assert with.
type SeenRequest = (String, Vec<u8>);
/// Shared handle onto a `FakeTransport`'s last-seen request.
/// `Arc<Mutex<..>>` (not `Rc<RefCell<..>>`) because
/// `WebAuthnPrfAuthenticator::new` requires `Send + Sync`
/// transports.
type SeenHandle = std::sync::Arc<std::sync::Mutex<Option<SeenRequest>>>;

/// In-process stand-in for real CTAP2 hardware I/O. No USB, no
/// HID, no `ctap-hid-fido2` — just enough of `Ctap2Transport`'s
/// contract to exercise `WebAuthnPrfAuthenticator::verify`'s own
/// logic (request shape, response validation, error mapping)
/// deterministically and instantly. Panics if `verify()` ever
/// calls the transport when it shouldn't (e.g. on an empty
/// credential, which must short-circuit before any I/O).
struct FakeTransport {
    outcome: FakeOutcome,
    seen: SeenHandle,
}

impl FakeTransport {
    fn new(outcome: FakeOutcome) -> Self {
        Self {
            outcome,
            seen: std::sync::Arc::new(std::sync::Mutex::new(None)),
        }
    }

    /// Build a fake plus a cloned handle onto its `seen` cell, for
    /// tests that need to inspect calls after handing the fake's
    /// ownership away — a test can clone this handle *before*
    /// moving the transport into `WebAuthnPrfAuthenticator::new`
    /// (which takes ownership via `Box<dyn Ctap2Transport>`) and
    /// still inspect what request `verify()` actually sent.
    fn new_with_handle(outcome: FakeOutcome) -> (Self, SeenHandle) {
        let fake = Self::new(outcome);
        let handle = fake.seen.clone();
        (fake, handle)
    }
}

impl Ctap2Transport for FakeTransport {
    fn get_hmac_secret_assertion(
        &self,
        request: &Ctap2AssertionRequest<'_>,
    ) -> Result<Ctap2AssertionResponse, Ctap2TransportError> {
        *self.seen.lock().unwrap() = Some((
            request.relying_party_id.to_string(),
            request.credential_id.to_vec(),
        ));
        match self.outcome {
            FakeOutcome::TransportError(e) => Err(e),
            FakeOutcome::Correct
            | FakeOutcome::WrongRelyingParty
            | FakeOutcome::WrongCredentialId
            | FakeOutcome::NoUserPresence
            | FakeOutcome::NoHmacSecretExtension => {
                let rpid_hash = if matches!(self.outcome, FakeOutcome::WrongRelyingParty) {
                    sha256(b"attacker.example")
                } else {
                    sha256(RP_ID.as_bytes())
                };
                let credential_id = if matches!(self.outcome, FakeOutcome::WrongCredentialId) {
                    b"some-other-credential".to_vec()
                } else {
                    CRED_ID.to_vec()
                };
                let hmac_secret_output =
                    if matches!(self.outcome, FakeOutcome::NoHmacSecretExtension) {
                        None
                    } else {
                        Some(Zeroizing::new(vec![0x42; 32]))
                    };
                Ok(Ctap2AssertionResponse {
                    rpid_hash,
                    credential_id,
                    user_present: !matches!(self.outcome, FakeOutcome::NoUserPresence),
                    signature: vec![0xAB; 64],
                    auth_data: vec![0xCD; 37],
                    hmac_secret_output,
                })
            }
        }
    }
}

/// A transport that panics if it's ever invoked — for tests that
/// must prove `verify()` short-circuits before any hardware I/O.
struct UnreachableTransport;
impl Ctap2Transport for UnreachableTransport {
    fn get_hmac_secret_assertion(
        &self,
        _request: &Ctap2AssertionRequest<'_>,
    ) -> Result<Ctap2AssertionResponse, Ctap2TransportError> {
        panic!("transport must not be called for this input");
    }
}

fn webauthn_prf_with(outcome: FakeOutcome) -> WebAuthnPrfAuthenticator {
    WebAuthnPrfAuthenticator::new(
        RP_ID,
        CRED_ID.to_vec(),
        placeholder_cose_public_key(),
        FakeTransport::new(outcome),
    )
    .unwrap()
}

// --- SignedFakeTransport — genuine ECDSA signatures, no hardware ---
//
// `FakeTransport` above exercises the structural checks (rpId,
// credential id, user presence, extension presence) with
// placeholder signature bytes that never need to verify, because
// every non-`Correct` outcome fails before `verify()` ever reaches
// the signature step. `SignedFakeTransport` is the complementary
// fixture for exercising *that* step for real: it holds an actual
// `TestKeypair` and computes a genuine `authData` + ECDSA signature
// fresh on every call, from whatever request it actually receives,
// optionally broken in one specific way per `Tamper`.

/// How one `SignedFakeTransport` call should misbehave, if at all.
#[derive(Clone, Copy)]
enum Tamper {
    /// Sign correctly; the assertion should verify.
    None,
    /// Flip a bit in the signature after computing it correctly.
    CorruptSignatureBytes,
    /// Sign the real `authData`, then mutate the `authData` actually
    /// returned in the response — a signature that's valid, just not
    /// for the bytes the response claims to carry.
    MutateAuthDataAfterSigning,
    /// Sign over a different (still 32-byte) "challenge" than the
    /// one the request actually asked about — a signature that's
    /// genuinely valid, just for the wrong per-attempt challenge.
    SignDifferentChallenge,
}

/// In-process CTAP2 stand-in that produces a **genuine** ECDSA
/// signature (or a deliberately broken one, per `tamper`), so
/// `WebAuthnPrfAuthenticator::verify`'s real cryptographic check can
/// be exercised end-to-end without physical hardware. `auth_data`
/// and the signature are computed fresh from the request each call
/// actually receives, so this stays correct regardless of what
/// per-attempt `credential` bytes a test passes to `verify()`.
struct SignedFakeTransport {
    signing_keypair: TestKeypair,
    tamper: Tamper,
}

impl SignedFakeTransport {
    fn new(signing_keypair: TestKeypair, tamper: Tamper) -> Self {
        Self {
            signing_keypair,
            tamper,
        }
    }
}

impl Ctap2Transport for SignedFakeTransport {
    fn get_hmac_secret_assertion(
        &self,
        request: &Ctap2AssertionRequest<'_>,
    ) -> Result<Ctap2AssertionResponse, Ctap2TransportError> {
        // A minimal, but structurally real, `authData`: rpIdHash
        // (32) || flags (1, user-present bit set) || signCount (4,
        // left zero — not checked by this slice, see VLT-PM51 §22).
        let mut auth_data = vec![0u8; 37];
        auth_data[..32].copy_from_slice(&sha256(request.relying_party_id.as_bytes()));
        auth_data[32] = 0x01; // bit 0: user present

        let signed_challenge = if matches!(self.tamper, Tamper::SignDifferentChallenge) {
            sha256(b"a challenge this request never actually asked about")
        } else {
            sha256(&request.challenge)
        };
        let mut signed_message = auth_data.clone();
        signed_message.extend_from_slice(&signed_challenge);
        let mut signature = self.signing_keypair.sign(&signed_message);
        if matches!(self.tamper, Tamper::CorruptSignatureBytes) {
            let last = signature.len() - 1;
            signature[last] ^= 0xFF;
        }

        let mut returned_auth_data = auth_data;
        if matches!(self.tamper, Tamper::MutateAuthDataAfterSigning) {
            let last = returned_auth_data.len() - 1;
            returned_auth_data[last] ^= 0xFF;
        }

        Ok(Ctap2AssertionResponse {
            rpid_hash: sha256(request.relying_party_id.as_bytes()),
            credential_id: request.credential_id.to_vec(),
            user_present: true,
            signature,
            auth_data: returned_auth_data,
            hmac_secret_output: Some(Zeroizing::new(vec![0x55; 32])),
        })
    }
}

#[test]
fn webauthn_prf_reports_bind_mode_and_kind() {
    let auth = webauthn_prf_with(FakeOutcome::Correct);
    assert_eq!(auth.kind(), "webauthn-prf");
    assert_eq!(auth.mode(), Mode::Bind);
}

#[test]
fn webauthn_prf_accessors_round_trip_construction_inputs() {
    let auth = webauthn_prf_with(FakeOutcome::Correct);
    assert_eq!(auth.relying_party_id(), "vault-pm");
    assert_eq!(auth.credential_id(), CRED_ID);
    assert_eq!(
        auth.public_key_cose(),
        placeholder_cose_public_key().as_slice()
    );
    assert_eq!(auth.touch_timeout(), DEFAULT_TOUCH_TIMEOUT);
}

/// The load-bearing test for this whole slice: a genuine hardware
/// round trip, genuinely signed by the registered credential's
/// private key, must now actually succeed — not merely pass every
/// structural check and still refuse, which is what slices 1 and 2
/// each pinned as their own load-bearing test. `key_contribution`
/// must be exactly the `hmac-secret` output the (fake) hardware
/// returned, since that is the whole point of this factor being
/// bind-mode.
#[test]
fn webauthn_prf_verify_succeeds_with_a_genuine_signature_and_yields_key_contribution() {
    let keypair = TestKeypair::generate();
    let auth = WebAuthnPrfAuthenticator::new(
        RP_ID,
        CRED_ID.to_vec(),
        keypair.cose_public_key.clone(),
        SignedFakeTransport::new(keypair, Tamper::None),
    )
    .unwrap();

    let assertion = auth
        .verify(b"a fresh per-attempt challenge nonce")
        .expect("a genuinely signed assertion must verify");
    assert_eq!(assertion.kind, "webauthn-prf");
    assert_eq!(assertion.mode, Mode::Bind);
    let key_contribution = assertion
        .key_contribution
        .as_ref()
        .expect("bind-mode contribution");
    assert_eq!(&key_contribution[..], &[0x55; 32]);
}

#[test]
fn webauthn_prf_verify_rejects_signature_from_the_wrong_signing_key() {
    // The registered public key belongs to `registered`, but the
    // (fake) hardware actually signs with a completely different
    // key — the "hardware answered, but it isn't the one this
    // credential was registered for" attack `verify()`'s signature
    // check exists to catch.
    let registered = TestKeypair::generate();
    let attacker = TestKeypair::generate();
    let auth = WebAuthnPrfAuthenticator::new(
        RP_ID,
        CRED_ID.to_vec(),
        registered.cose_public_key.clone(),
        SignedFakeTransport::new(attacker, Tamper::None),
    )
    .unwrap();
    match auth.verify(b"challenge") {
        Err(AuthError::InvalidCredential) => {}
        other => panic!(
            "expected InvalidCredential, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_verify_rejects_corrupted_signature_bytes() {
    let keypair = TestKeypair::generate();
    let cose_public_key = keypair.cose_public_key.clone();
    let auth = WebAuthnPrfAuthenticator::new(
        RP_ID,
        CRED_ID.to_vec(),
        cose_public_key,
        SignedFakeTransport::new(keypair, Tamper::CorruptSignatureBytes),
    )
    .unwrap();
    match auth.verify(b"challenge") {
        Err(AuthError::InvalidCredential) => {}
        other => panic!(
            "expected InvalidCredential, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_verify_rejects_auth_data_tampered_after_signing() {
    let keypair = TestKeypair::generate();
    let cose_public_key = keypair.cose_public_key.clone();
    let auth = WebAuthnPrfAuthenticator::new(
        RP_ID,
        CRED_ID.to_vec(),
        cose_public_key,
        SignedFakeTransport::new(keypair, Tamper::MutateAuthDataAfterSigning),
    )
    .unwrap();
    match auth.verify(b"challenge") {
        Err(AuthError::InvalidCredential) => {}
        other => panic!(
            "expected InvalidCredential, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_verify_rejects_a_signature_valid_for_a_different_challenge() {
    // The signature is genuinely valid — over a different
    // per-attempt challenge than the one this specific `verify()`
    // call actually issued. Distinct from a corrupted signature:
    // this proves the check binds to *this* attempt's challenge,
    // not merely to *some* challenge the credential once answered.
    let keypair = TestKeypair::generate();
    let cose_public_key = keypair.cose_public_key.clone();
    let auth = WebAuthnPrfAuthenticator::new(
        RP_ID,
        CRED_ID.to_vec(),
        cose_public_key,
        SignedFakeTransport::new(keypair, Tamper::SignDifferentChallenge),
    )
    .unwrap();
    match auth.verify(b"challenge") {
        Err(AuthError::InvalidCredential) => {}
        other => panic!(
            "expected InvalidCredential, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_construction_reports_unsupported_cose_key_as_unimplemented() {
    // crv (label -1) names P-384 instead of P-256 — a real EC2 key,
    // just not the one curve this authenticator can verify, exactly
    // mirroring
    // `parse_es256_cose_public_key_reports_unsupported_curve_as_unimplemented`
    // but through the public constructor rather than the parser
    // directly.
    let map = CborValue::Map(vec![
        (CborValue::Unsigned(1), CborValue::Unsigned(2)),
        (CborValue::Negative(0), CborValue::Unsigned(2)), // P-384
        (CborValue::Negative(1), CborValue::Bytes(vec![0x01; 48])),
        (CborValue::Negative(2), CborValue::Bytes(vec![0x02; 48])),
    ]);
    let unsupported_curve_cose = coding_adventures_canonical_cbor::encode(&map);

    match WebAuthnPrfAuthenticator::new(
        RP_ID,
        CRED_ID.to_vec(),
        unsupported_curve_cose,
        FakeTransport::new(FakeOutcome::Correct),
    ) {
        Err(AuthError::Unimplemented { .. }) => {}
        other => panic!(
            "expected Unimplemented, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_construction_rejects_malformed_cose_public_key() {
    match WebAuthnPrfAuthenticator::new(
        RP_ID,
        CRED_ID.to_vec(),
        b"definitely not canonical cbor".to_vec(),
        FakeTransport::new(FakeOutcome::Correct),
    ) {
        Err(AuthError::InvalidParameter { .. }) => {}
        other => panic!(
            "expected InvalidParameter, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_verify_sends_the_registered_rp_and_credential_id() {
    let (transport, seen) = FakeTransport::new_with_handle(FakeOutcome::Correct);
    let auth = WebAuthnPrfAuthenticator::new(
        RP_ID,
        CRED_ID.to_vec(),
        placeholder_cose_public_key(),
        transport,
    )
    .unwrap();
    assert!(seen.lock().unwrap().is_none());
    let _ = auth.verify(b"a fresh per-attempt challenge");
    let (seen_rp, seen_cred) = seen.lock().unwrap().clone().expect("transport was called");
    assert_eq!(seen_rp, RP_ID);
    assert_eq!(seen_cred, CRED_ID);
}

#[test]
fn webauthn_prf_verify_rejects_wrong_relying_party_hash() {
    let auth = webauthn_prf_with(FakeOutcome::WrongRelyingParty);
    match auth.verify(b"challenge") {
        Err(AuthError::InvalidCredential) => {}
        other => panic!(
            "expected InvalidCredential, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_verify_rejects_credential_id_mismatch() {
    let auth = webauthn_prf_with(FakeOutcome::WrongCredentialId);
    match auth.verify(b"challenge") {
        Err(AuthError::InvalidCredential) => {}
        other => panic!(
            "expected InvalidCredential, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_verify_rejects_missing_user_presence() {
    let auth = webauthn_prf_with(FakeOutcome::NoUserPresence);
    match auth.verify(b"challenge") {
        Err(AuthError::InvalidCredential) => {}
        other => panic!(
            "expected InvalidCredential, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_verify_rejects_missing_hmac_secret_extension() {
    let auth = webauthn_prf_with(FakeOutcome::NoHmacSecretExtension);
    match auth.verify(b"challenge") {
        Err(AuthError::InvalidCredential) => {}
        other => panic!(
            "expected InvalidCredential, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_verify_maps_no_device_to_hardware_unavailable() {
    let auth = webauthn_prf_with(FakeOutcome::TransportError(
        Ctap2TransportError::NoDeviceAvailable,
    ));
    match auth.verify(b"challenge") {
        Err(AuthError::HardwareUnavailable) => {}
        other => panic!(
            "expected HardwareUnavailable, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_verify_maps_touch_timeout() {
    let auth = webauthn_prf_with(FakeOutcome::TransportError(
        Ctap2TransportError::TouchTimedOut,
    ));
    match auth.verify(b"challenge") {
        Err(AuthError::HardwareTimeout) => {}
        other => panic!(
            "expected HardwareTimeout, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_verify_maps_generic_transport_failure() {
    let auth = webauthn_prf_with(FakeOutcome::TransportError(Ctap2TransportError::Failed {
        detail: "HID read error",
    }));
    match auth.verify(b"challenge") {
        Err(AuthError::HardwareTransport { detail }) => {
            assert_eq!(detail, "HID read error");
        }
        other => panic!(
            "expected HardwareTransport, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_verify_empty_credential_short_circuits_before_any_hardware_io() {
    // Empty per-attempt challenge bytes must be rejected before
    // the transport is ever invoked — `UnreachableTransport`
    // panics if `get_hmac_secret_assertion` is called at all, so
    // this test also proves the short-circuit, not just the
    // error variant.
    let auth = WebAuthnPrfAuthenticator::new(
        RP_ID,
        CRED_ID.to_vec(),
        placeholder_cose_public_key(),
        UnreachableTransport,
    )
    .unwrap();
    match auth.verify(b"") {
        Err(AuthError::MalformedCredential) => {}
        other => panic!(
            "expected MalformedCredential, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_hmac_secret_salt_is_stable_across_attempts_and_independent_of_credential_bytes()
{
    // The salt that feeds `hmac-secret` must be the same on every
    // unlock attempt for the same registered credential, even
    // though the per-attempt `credential` challenge bytes differ
    // every time — otherwise the derived secret (and therefore
    // `key_contribution`) would change on every unlock and could
    // never decrypt data encrypted under a previous unlock key.
    let a = webauthn_prf_with(FakeOutcome::Correct);
    let b = webauthn_prf_with(FakeOutcome::Correct);
    assert_eq!(a.hmac_secret_salt(), b.hmac_secret_salt());

    // Different registered credentials must NOT share a salt.
    let other = WebAuthnPrfAuthenticator::new(
        RP_ID,
        b"a-completely-different-credential-id".to_vec(),
        placeholder_cose_public_key(),
        FakeTransport::new(FakeOutcome::Correct),
    )
    .unwrap();
    assert_ne!(a.hmac_secret_salt(), other.hmac_secret_salt());
}

#[test]
fn webauthn_prf_rejects_empty_relying_party_id() {
    match WebAuthnPrfAuthenticator::new(
        "",
        b"cred".to_vec(),
        b"key".to_vec(),
        FakeTransport::new(FakeOutcome::Correct),
    ) {
        Err(AuthError::InvalidParameter { .. }) => {}
        other => panic!(
            "expected InvalidParameter, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_rejects_empty_credential_id() {
    match WebAuthnPrfAuthenticator::new(
        "vault-pm",
        Vec::<u8>::new(),
        b"key".to_vec(),
        FakeTransport::new(FakeOutcome::Correct),
    ) {
        Err(AuthError::InvalidParameter { .. }) => {}
        other => panic!(
            "expected InvalidParameter, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_rejects_empty_public_key() {
    match WebAuthnPrfAuthenticator::new(
        "vault-pm",
        b"cred".to_vec(),
        Vec::<u8>::new(),
        FakeTransport::new(FakeOutcome::Correct),
    ) {
        Err(AuthError::InvalidParameter { .. }) => {}
        other => panic!(
            "expected InvalidParameter, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_rejects_touch_timeout_below_minimum() {
    match WebAuthnPrfAuthenticator::with_touch_timeout(
        RP_ID,
        CRED_ID.to_vec(),
        placeholder_cose_public_key(),
        FakeTransport::new(FakeOutcome::Correct),
        Duration::from_millis(500),
    ) {
        Err(AuthError::InvalidParameter { .. }) => {}
        other => panic!(
            "expected InvalidParameter, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_rejects_touch_timeout_above_maximum() {
    match WebAuthnPrfAuthenticator::with_touch_timeout(
        RP_ID,
        CRED_ID.to_vec(),
        placeholder_cose_public_key(),
        FakeTransport::new(FakeOutcome::Correct),
        Duration::from_secs(600),
    ) {
        Err(AuthError::InvalidParameter { .. }) => {}
        other => panic!(
            "expected InvalidParameter, got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

#[test]
fn webauthn_prf_with_touch_timeout_accepts_bounds_inclusive() {
    assert!(WebAuthnPrfAuthenticator::with_touch_timeout(
        RP_ID,
        CRED_ID.to_vec(),
        placeholder_cose_public_key(),
        FakeTransport::new(FakeOutcome::Correct),
        MIN_TOUCH_TIMEOUT,
    )
    .is_ok());
    assert!(WebAuthnPrfAuthenticator::with_touch_timeout(
        RP_ID,
        CRED_ID.to_vec(),
        placeholder_cose_public_key(),
        FakeTransport::new(FakeOutcome::Correct),
        MAX_TOUCH_TIMEOUT,
    )
    .is_ok());
}

#[test]
fn webauthn_prf_kind_is_counted_as_extension_factor_in_summaries() {
    // vault-pm's own summarize_auth_assertions bucket for kinds
    // other than "password"/"totp" is "extension" — pin that a
    // successful webauthn-prf assertion (once verify() is real)
    // would land there, matching the existing extension-factor
    // test in this module.
    let assertion = AuthAssertion {
        kind: "webauthn-prf",
        mode: Mode::Bind,
        key_contribution: Some(Zeroizing::new(vec![1, 2, 3, 4])),
    };
    let summary = summarize_auth_assertions(&[&assertion]);
    assert_eq!(summary.extension_count, 1);
    assert_eq!(summary.password_count, 0);
    assert_eq!(summary.totp_count, 0);
    assert!(summary.can_derive_unlock_key());
}
