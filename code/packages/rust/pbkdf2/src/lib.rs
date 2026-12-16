//! # PBKDF2 — Password-Based Key Derivation Function 2 (RFC 8018)
//!
//! ## What Is PBKDF2?
//!
//! PBKDF2 derives a cryptographic key from a password by applying a pseudorandom
//! function (PRF) — typically HMAC — `c` times per output block. The iteration
//! count `c` is the tunable cost parameter: every password guess during a
//! brute-force attack requires the same `c` PRF calls.
//!
//! Real-world uses:
//! - WPA2 Wi-Fi — PBKDF2-HMAC-SHA1, 4096 iterations
//! - Django password hasher — PBKDF2-HMAC-SHA256, 720,000 iterations (2024)
//! - macOS Keychain — PBKDF2-HMAC-SHA256
//! - LUKS disk encryption — PBKDF2 with configurable hash
//!
//! ## Algorithm (RFC 8018 § 5.2)
//!
//! ```text
//! DK = T_1 || T_2 || ... || T_⌈dkLen/hLen⌉    (first dkLen bytes)
//!
//! T_i = U_1 XOR U_2 XOR ... XOR U_c
//!
//! U_1 = PRF(Password, Salt || INT_32_BE(i))
//! U_j = PRF(Password, U_{j-1})   for j = 2..c
//! ```
//!
//! The block index `i` is encoded as a 4-byte big-endian integer appended to
//! the salt. This makes each block's first U value unique.
//!
//! ## Example
//!
//! ```rust
//! use coding_adventures_pbkdf2::{pbkdf2_hmac_sha256, Pbkdf2Error};
//!
//! let dk = pbkdf2_hmac_sha256(b"password", b"salt", 1, 20, false).unwrap();
//! // RFC 7914 Appendix B — first 20 bytes:
//! assert_eq!(dk.len(), 20);
//! ```

use coding_adventures_hmac::{hmac, hmac_sha1, hmac_sha256, hmac_sha512};
use coding_adventures_sha1::sum1 as sha1;
use coding_adventures_sha256::sha256;
use coding_adventures_sha512::sum512 as sha512;

// ─────────────────────────────────────────────────────────────────────────────
// Error type
// ─────────────────────────────────────────────────────────────────────────────

/// Errors that PBKDF2 functions can return.
#[derive(Debug, PartialEq, Eq)]
pub enum Pbkdf2Error {
    /// Password has zero length. An empty password provides no entropy.
    EmptyPassword,
    /// Iteration count is zero or would overflow. Must be ≥ 1.
    InvalidIterations,
    /// Key length is zero or exceeds the 2^20 practical upper bound.
    InvalidKeyLength,
    /// Key length exceeds the practical 2^20 limit (1 MiB). RFC 8018 § 5.2
    /// imposes (2^32−1)×hLen as the hard cap; we apply a tighter bound to
    /// prevent memory-exhaustion DoS and integer-overflow in block counting.
    KeyLengthTooLarge,
    /// The underlying PRF returned an error. This should not happen when the
    /// password is non-empty (validated before calling the PRF), but is
    /// returned rather than panicking if the HMAC implementation ever changes.
    PrfError,
}

impl std::fmt::Display for Pbkdf2Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Pbkdf2Error::EmptyPassword => write!(f, "pbkdf2: password must not be empty"),
            Pbkdf2Error::InvalidIterations => write!(f, "pbkdf2: iterations must be positive"),
            Pbkdf2Error::InvalidKeyLength => write!(f, "pbkdf2: key_length must be positive"),
            Pbkdf2Error::KeyLengthTooLarge => write!(f, "pbkdf2: key_length must not exceed 2^20 (1 MiB)"),
            Pbkdf2Error::PrfError => write!(f, "pbkdf2: pseudorandom function returned an error"),
        }
    }
}

impl std::error::Error for Pbkdf2Error {}

// ─────────────────────────────────────────────────────────────────────────────
// Core loop (generic over the PRF closure)
// ─────────────────────────────────────────────────────────────────────────────

/// Generic PBKDF2 — used internally by all public convenience functions.
///
/// `prf(key, msg)` must return exactly `h_len` bytes or propagate an error.
/// Using a fallible closure (`Result`) instead of a panicking one ensures that
/// PRF failures surface as a `Pbkdf2Error::PrfError` rather than an
/// unrecoverable panic — important because library panics cannot be caught
/// across FFI boundaries.
fn pbkdf2_core<F>(
    prf: F,
    h_len: usize,
    password: &[u8],
    salt: &[u8],
    iterations: usize,
    key_length: usize,
    allow_empty_password: bool,
) -> Result<Vec<u8>, Pbkdf2Error>
where
    F: Fn(&[u8], &[u8]) -> Result<Vec<u8>, Pbkdf2Error>,
{
    if password.is_empty() && !allow_empty_password {
        return Err(Pbkdf2Error::EmptyPassword);
    }
    if iterations == 0 {
        return Err(Pbkdf2Error::InvalidIterations);
    }
    if key_length == 0 {
        return Err(Pbkdf2Error::InvalidKeyLength);
    }
    // Enforce a practical upper bound to prevent memory-exhaustion DoS and to
    // guarantee the num_blocks cast to u32 cannot truncate silently.
    // RFC 8018 § 5.2 hard cap is (2^32−1)×hLen; we apply 2^20 (1 MiB).
    if key_length > 1 << 20 {
        return Err(Pbkdf2Error::KeyLengthTooLarge);
    }

    // Number of h_len-sized output blocks needed.
    // Safe: key_length ≤ 2^20 and h_len ≤ 64, so num_blocks ≤ 2^20 / 1 = 2^20 ≤ u32::MAX.
    let num_blocks = key_length.div_ceil(h_len);
    let mut dk = Vec::with_capacity(num_blocks * h_len);

    for i in 1u32..=(num_blocks as u32) {
        // Seed = Salt || INT_32_BE(i)
        // INT_32_BE encodes the block counter as a 4-byte big-endian integer.
        let mut seed = Vec::with_capacity(salt.len() + 4);
        seed.extend_from_slice(salt);
        seed.extend_from_slice(&i.to_be_bytes());

        // U_1 = PRF(Password, Seed)
        let u = prf(password, &seed)?;

        // t accumulates the XOR of all U values for this block.
        let mut t = u.clone();

        // U_j = PRF(Password, U_{j-1}), XOR each into t.
        let mut prev = u;
        for _ in 1..iterations {
            let next = prf(password, &prev)?;
            for (a, b) in t.iter_mut().zip(next.iter()) {
                *a ^= b;
            }
            prev = next;
        }

        dk.extend_from_slice(&t);
    }

    dk.truncate(key_length);
    Ok(dk)
}

// ─────────────────────────────────────────────────────────────────────────────
// Public API — concrete PRF variants
// ─────────────────────────────────────────────────────────────────────────────

/// PBKDF2 with HMAC-SHA1 as the PRF.
///
/// hLen = 20 bytes (160-bit SHA-1 output).
/// Used in WPA2 (4096 iterations). For new systems prefer SHA-256.
///
/// # RFC 6070 test vector
/// ```rust
/// use coding_adventures_pbkdf2::pbkdf2_hmac_sha1_hex;
/// let h = pbkdf2_hmac_sha1_hex(b"password", b"salt", 1, 20, false).unwrap();
/// assert_eq!(h, "0c60c80f961f0e71f3a9b524af6012062fe037a6");
/// ```
pub fn pbkdf2_hmac_sha1(
    password: &[u8],
    salt: &[u8],
    iterations: usize,
    key_length: usize,
    allow_empty_password: bool,
) -> Result<Vec<u8>, Pbkdf2Error> {
    if allow_empty_password && password.is_empty() {
        // Use the low-level hmac() which has no empty-key guard,
        // allowing RFC-compliant use with empty passwords.
        pbkdf2_core(
            |key, msg| Ok(hmac(|d| sha1(d).to_vec(), 64, key, msg)),
            20,
            password,
            salt,
            iterations,
            key_length,
            true,
        )
    } else {
        pbkdf2_core(
            |key, msg| hmac_sha1(key, msg).map(|v| v.to_vec()).map_err(|_| Pbkdf2Error::PrfError),
            20,
            password,
            salt,
            iterations,
            key_length,
            allow_empty_password,
        )
    }
}

/// PBKDF2 with HMAC-SHA256 as the PRF.
///
/// hLen = 32 bytes (256-bit SHA-256 output).
/// Recommended for new systems (OWASP 2023: ≥ 600,000 iterations).
///
/// # RFC 7914 test vector
/// ```rust
/// use coding_adventures_pbkdf2::pbkdf2_hmac_sha256_hex;
/// let h = pbkdf2_hmac_sha256_hex(b"passwd", b"salt", 1, 64, false).unwrap();
/// assert!(h.starts_with("55ac046e56e3089f"));
/// ```
pub fn pbkdf2_hmac_sha256(
    password: &[u8],
    salt: &[u8],
    iterations: usize,
    key_length: usize,
    allow_empty_password: bool,
) -> Result<Vec<u8>, Pbkdf2Error> {
    if allow_empty_password && password.is_empty() {
        // Use the low-level hmac() which has no empty-key guard,
        // allowing RFC-compliant use with empty passwords (e.g. scrypt
        // RFC 7914 test vector 1: scrypt("", "", 16, 1, 1, 64)).
        pbkdf2_core(
            |key, msg| Ok(hmac(|d| sha256(d).to_vec(), 64, key, msg)),
            32,
            password,
            salt,
            iterations,
            key_length,
            true,
        )
    } else {
        pbkdf2_core(
            |key, msg| hmac_sha256(key, msg).map(|v| v.to_vec()).map_err(|_| Pbkdf2Error::PrfError),
            32,
            password,
            salt,
            iterations,
            key_length,
            allow_empty_password,
        )
    }
}

/// PBKDF2 with HMAC-SHA512 as the PRF.
///
/// hLen = 64 bytes (512-bit SHA-512 output).
pub fn pbkdf2_hmac_sha512(
    password: &[u8],
    salt: &[u8],
    iterations: usize,
    key_length: usize,
    allow_empty_password: bool,
) -> Result<Vec<u8>, Pbkdf2Error> {
    if allow_empty_password && password.is_empty() {
        // Use the low-level hmac() which has no empty-key guard.
        // SHA-512 uses a 128-byte block size.
        pbkdf2_core(
            |key, msg| Ok(hmac(|d| sha512(d).to_vec(), 128, key, msg)),
            64,
            password,
            salt,
            iterations,
            key_length,
            true,
        )
    } else {
        pbkdf2_core(
            |key, msg| hmac_sha512(key, msg).map(|v| v.to_vec()).map_err(|_| Pbkdf2Error::PrfError),
            64,
            password,
            salt,
            iterations,
            key_length,
            allow_empty_password,
        )
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Hex convenience wrappers
// ─────────────────────────────────────────────────────────────────────────────

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

/// Like `pbkdf2_hmac_sha1` but returns a lowercase hex string.
pub fn pbkdf2_hmac_sha1_hex(
    password: &[u8],
    salt: &[u8],
    iterations: usize,
    key_length: usize,
    allow_empty_password: bool,
) -> Result<String, Pbkdf2Error> {
    pbkdf2_hmac_sha1(password, salt, iterations, key_length, allow_empty_password).map(|dk| to_hex(&dk))
}

/// Like `pbkdf2_hmac_sha256` but returns a lowercase hex string.
pub fn pbkdf2_hmac_sha256_hex(
    password: &[u8],
    salt: &[u8],
    iterations: usize,
    key_length: usize,
    allow_empty_password: bool,
) -> Result<String, Pbkdf2Error> {
    pbkdf2_hmac_sha256(password, salt, iterations, key_length, allow_empty_password).map(|dk| to_hex(&dk))
}

/// Like `pbkdf2_hmac_sha512` but returns a lowercase hex string.
pub fn pbkdf2_hmac_sha512_hex(
    password: &[u8],
    salt: &[u8],
    iterations: usize,
    key_length: usize,
    allow_empty_password: bool,
) -> Result<String, Pbkdf2Error> {
    pbkdf2_hmac_sha512(password, salt, iterations, key_length, allow_empty_password).map(|dk| to_hex(&dk))
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests;
