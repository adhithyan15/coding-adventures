use super::*;

// ── Salsa20/8 tests ───────────────────────────────────────────────────────
//
// The Salsa20/8 core is tested indirectly via the RFC 7914 scrypt end-to-end
// vectors in integration_test.rs (rfc7914_vector1 passes → Salsa20/8 is
// correct). Here we test structural properties only.

#[test]
fn salsa20_8_deterministic() {
    // Same input must always produce the same output.
    let input: [u8; 64] = [1u8; 64];
    assert_eq!(salsa20_8(&input), salsa20_8(&input));
}

#[test]
fn salsa20_8_output_length() {
    // Output is always exactly 64 bytes.
    let input = [0xabu8; 64];
    assert_eq!(salsa20_8(&input).len(), 64);
}

#[test]
fn salsa20_8_different_inputs_produce_different_outputs() {
    // The function must not be constant — different inputs must differ.
    let a = salsa20_8(&[0x01u8; 64]);
    let b = salsa20_8(&[0x02u8; 64]);
    assert_ne!(a, b);
}

#[test]
fn salsa20_8_nonzero_for_nonzero_input() {
    // A non-zero input must produce a non-zero output.
    let input = [0x42u8; 64];
    let out = salsa20_8(&input);
    assert_ne!(out, [0u8; 64]);
}

// ── scrypt parameter validation ───────────────────────────────────────────

#[test]
fn rejects_n_less_than_2() {
    assert_eq!(scrypt(b"p", b"s", 1, 1, 1, 32), Err(ScryptError::InvalidN));
}

#[test]
fn rejects_n_zero() {
    assert_eq!(scrypt(b"p", b"s", 0, 1, 1, 32), Err(ScryptError::InvalidN));
}

#[test]
fn rejects_n_not_power_of_two() {
    assert_eq!(scrypt(b"p", b"s", 3, 1, 1, 32), Err(ScryptError::InvalidN));
    assert_eq!(scrypt(b"p", b"s", 6, 1, 1, 32), Err(ScryptError::InvalidN));
    assert_eq!(scrypt(b"p", b"s", 100, 1, 1, 32), Err(ScryptError::InvalidN));
}

#[test]
fn rejects_n_too_large() {
    // (1 << 20) + 1 = 1048577. Check NTooLarge before InvalidN so this
    // returns NTooLarge regardless of whether 1048577 is a power of two.
    assert_eq!(scrypt(b"p", b"s", (1 << 20) + 1, 1, 1, 32), Err(ScryptError::NTooLarge));
    // Also verify that 2^21 (a power-of-two but above the cap) returns NTooLarge.
    assert_eq!(scrypt(b"p", b"s", 1 << 21, 1, 1, 32), Err(ScryptError::NTooLarge));
}

#[test]
fn accepts_n_exactly_at_limit() {
    // N = 2^20 is exactly at the limit and must be accepted.
    // (This will be slow! Lower N for the quick test.)
    // Just test the boundary condition with a small dk_len.
    assert!(scrypt(b"p", b"s", 1 << 20, 1, 1, 1).is_ok());
}

#[test]
fn rejects_r_zero() {
    assert_eq!(scrypt(b"p", b"s", 2, 0, 1, 32), Err(ScryptError::InvalidR));
}

#[test]
fn rejects_p_zero() {
    assert_eq!(scrypt(b"p", b"s", 2, 1, 0, 32), Err(ScryptError::InvalidP));
}

#[test]
fn rejects_dk_len_zero() {
    assert_eq!(scrypt(b"p", b"s", 2, 1, 1, 0), Err(ScryptError::InvalidKeyLength));
}

#[test]
fn rejects_dk_len_too_large() {
    assert_eq!(scrypt(b"p", b"s", 2, 1, 1, (1 << 20) + 1), Err(ScryptError::KeyLengthTooLarge));
}

#[test]
fn rejects_pr_too_large() {
    // p * r > 2^30
    assert_eq!(scrypt(b"p", b"s", 2, 1 << 15, 1 << 16, 32), Err(ScryptError::PRTooLarge));
}

#[test]
fn rejects_b_len_too_large() {
    // p=1, r=2^24: p*r = 2^24 ≤ 2^30 (passes old guard), but
    // p*128*r = 2^31 > 2^30 (triggers new memory-cap guard).
    assert_eq!(scrypt(b"p", b"s", 2, 1 << 24, 1, 32), Err(ScryptError::PRTooLarge));
}

// ── scrypt output properties ──────────────────────────────────────────────

#[test]
fn output_length_matches_dk_len() {
    for len in [1, 16, 32, 64, 100] {
        let result = scrypt(b"pw", b"salt", 16, 1, 1, len).unwrap();
        assert_eq!(result.len(), len, "dk_len={}", len);
    }
}

#[test]
fn deterministic_output() {
    let a = scrypt(b"password", b"salt", 16, 1, 1, 32).unwrap();
    let b = scrypt(b"password", b"salt", 16, 1, 1, 32).unwrap();
    assert_eq!(a, b);
}

#[test]
fn password_sensitivity() {
    let a = scrypt(b"password1", b"salt", 16, 1, 1, 32).unwrap();
    let b = scrypt(b"password2", b"salt", 16, 1, 1, 32).unwrap();
    assert_ne!(a, b);
}

#[test]
fn salt_sensitivity() {
    let a = scrypt(b"password", b"salt1", 16, 1, 1, 32).unwrap();
    let b = scrypt(b"password", b"salt2", 16, 1, 1, 32).unwrap();
    assert_ne!(a, b);
}

#[test]
fn n_sensitivity() {
    let a = scrypt(b"password", b"salt", 16, 1, 1, 32).unwrap();
    let b = scrypt(b"password", b"salt", 32, 1, 1, 32).unwrap();
    assert_ne!(a, b);
}

#[test]
fn accepts_empty_password() {
    // RFC 7914 vector 1 uses empty password and salt.
    let result = scrypt(b"", b"", 16, 1, 1, 32);
    assert!(result.is_ok());
}

#[test]
fn accepts_empty_salt() {
    let result = scrypt(b"password", b"", 16, 1, 1, 32);
    assert!(result.is_ok());
}
