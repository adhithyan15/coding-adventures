use super::*;

fn from_hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

// ── RFC 6070 PBKDF2-HMAC-SHA1 ──────────────────────────────────────────

#[test]
fn rfc6070_sha1_c1() {
    let dk = pbkdf2_hmac_sha1(b"password", b"salt", 1, 20, false).unwrap();
    assert_eq!(dk, from_hex("0c60c80f961f0e71f3a9b524af6012062fe037a6"));
}

#[test]
fn rfc6070_sha1_c4096() {
    let dk = pbkdf2_hmac_sha1(b"password", b"salt", 4096, 20, false).unwrap();
    assert_eq!(dk, from_hex("4b007901b765489abead49d926f721d065a429c1"));
}

#[test]
fn rfc6070_sha1_long_password_salt() {
    let dk = pbkdf2_hmac_sha1(
        b"passwordPASSWORDpassword",
        b"saltSALTsaltSALTsaltSALTsaltSALTsalt",
        4096,
        25,
        false,
    )
    .unwrap();
    assert_eq!(
        dk,
        from_hex("3d2eec4fe41c849b80c8d83662c0e44a8b291a964cf2f07038")
    );
}

#[test]
fn rfc6070_sha1_null_bytes() {
    let dk = pbkdf2_hmac_sha1(b"pass\x00word", b"sa\x00lt", 4096, 16, false).unwrap();
    assert_eq!(dk, from_hex("56fa6aa75548099dcc37d7f03425e0c3"));
}

// ── RFC 7914 PBKDF2-HMAC-SHA256 ────────────────────────────────────────

#[test]
fn rfc7914_sha256_c1_64bytes() {
    let dk = pbkdf2_hmac_sha256(b"passwd", b"salt", 1, 64, false).unwrap();
    let expected = from_hex(
        "55ac046e56e3089fec1691c22544b605\
         f94185216dde0465e68b9d57c20dacbc\
         49ca9cccf179b645991664b39d77ef31\
         7c71b845b1e30bd509112041d3a19783",
    );
    assert_eq!(dk, expected);
}

#[test]
fn sha256_output_length() {
    let dk = pbkdf2_hmac_sha256(b"key", b"salt", 1, 32, false).unwrap();
    assert_eq!(dk.len(), 32);
}

#[test]
fn sha256_truncation_consistency() {
    let short = pbkdf2_hmac_sha256(b"key", b"salt", 1, 16, false).unwrap();
    let full = pbkdf2_hmac_sha256(b"key", b"salt", 1, 32, false).unwrap();
    assert_eq!(short, full[..16]);
}

#[test]
fn sha256_multi_block() {
    let dk64 = pbkdf2_hmac_sha256(b"password", b"salt", 1, 64, false).unwrap();
    let dk32 = pbkdf2_hmac_sha256(b"password", b"salt", 1, 32, false).unwrap();
    assert_eq!(dk64.len(), 64);
    assert_eq!(&dk64[..32], &dk32[..]);
}

// ── SHA-512 sanity checks ──────────────────────────────────────────────

#[test]
fn sha512_output_length() {
    let dk = pbkdf2_hmac_sha512(b"secret", b"nacl", 1, 64, false).unwrap();
    assert_eq!(dk.len(), 64);
}

#[test]
fn sha512_truncation() {
    let short = pbkdf2_hmac_sha512(b"secret", b"nacl", 1, 32, false).unwrap();
    let full = pbkdf2_hmac_sha512(b"secret", b"nacl", 1, 64, false).unwrap();
    assert_eq!(short, full[..32]);
}

// ── Hex variants ──────────────────────────────────────────────────────

#[test]
fn hex_sha1_rfc6070() {
    let h = pbkdf2_hmac_sha1_hex(b"password", b"salt", 1, 20, false).unwrap();
    assert_eq!(h, "0c60c80f961f0e71f3a9b524af6012062fe037a6");
}

#[test]
fn hex_sha256_matches_bytes() {
    let dk = pbkdf2_hmac_sha256(b"passwd", b"salt", 1, 32, false).unwrap();
    let h = pbkdf2_hmac_sha256_hex(b"passwd", b"salt", 1, 32, false).unwrap();
    assert_eq!(h, to_hex(&dk));
}

// ── Validation ────────────────────────────────────────────────────────

#[test]
fn empty_password_returns_error() {
    assert_eq!(
        pbkdf2_hmac_sha256(b"", b"salt", 1, 32, false),
        Err(Pbkdf2Error::EmptyPassword)
    );
    assert_eq!(
        pbkdf2_hmac_sha1(b"", b"salt", 1, 20, false),
        Err(Pbkdf2Error::EmptyPassword)
    );
    assert_eq!(
        pbkdf2_hmac_sha512(b"", b"salt", 1, 64, false),
        Err(Pbkdf2Error::EmptyPassword)
    );
}

#[test]
fn empty_password_allowed_when_flag_set() {
    // When allow_empty_password=true, an empty password is permitted.
    // This supports use-cases like scrypt RFC 7914 vector 1 (password="").
    let dk = pbkdf2_hmac_sha256(b"", b"salt", 1, 32, true).unwrap();
    assert_eq!(dk.len(), 32);
    let dk1 = pbkdf2_hmac_sha1(b"", b"salt", 1, 20, true).unwrap();
    assert_eq!(dk1.len(), 20);
    let dk5 = pbkdf2_hmac_sha512(b"", b"salt", 1, 64, true).unwrap();
    assert_eq!(dk5.len(), 64);
}

#[test]
fn zero_iterations_returns_error() {
    assert_eq!(
        pbkdf2_hmac_sha256(b"pw", b"salt", 0, 32, false),
        Err(Pbkdf2Error::InvalidIterations)
    );
}

#[test]
fn zero_key_length_returns_error() {
    assert_eq!(
        pbkdf2_hmac_sha256(b"pw", b"salt", 1, 0, false),
        Err(Pbkdf2Error::InvalidKeyLength)
    );
}

#[test]
fn empty_salt_is_allowed() {
    let dk = pbkdf2_hmac_sha256(b"password", b"", 1, 32, false).unwrap();
    assert_eq!(dk.len(), 32);
}

#[test]
fn deterministic() {
    let a = pbkdf2_hmac_sha256(b"secret", b"nacl", 100, 32, false).unwrap();
    let b = pbkdf2_hmac_sha256(b"secret", b"nacl", 100, 32, false).unwrap();
    assert_eq!(a, b);
}

#[test]
fn different_salts() {
    let a = pbkdf2_hmac_sha256(b"password", b"salt1", 1, 32, false).unwrap();
    let b = pbkdf2_hmac_sha256(b"password", b"salt2", 1, 32, false).unwrap();
    assert_ne!(a, b);
}

#[test]
fn different_passwords() {
    let a = pbkdf2_hmac_sha256(b"password1", b"salt", 1, 32, false).unwrap();
    let b = pbkdf2_hmac_sha256(b"password2", b"salt", 1, 32, false).unwrap();
    assert_ne!(a, b);
}

#[test]
fn different_iterations() {
    let a = pbkdf2_hmac_sha256(b"password", b"salt", 1, 32, false).unwrap();
    let b = pbkdf2_hmac_sha256(b"password", b"salt", 2, 32, false).unwrap();
    assert_ne!(a, b);
}
