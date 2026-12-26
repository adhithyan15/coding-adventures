//! PBKDF2 (RFC 8018 section 5.2) with AES-CMAC-PRF-128 (RFC 4615) as its
//! pseudo-random function: turning a passphrase into a key, slowly on purpose.
//!
//! The best known use is the commissioning key of a low-power mesh network,
//! derived from a passphrase with 16384 iterations.
//!
//! # Why iterate
//!
//! A passphrase is guessable. Someone who records traffic can try guesses
//! offline, so each guess is made to cost many block cipher calls:
//!
//! ```text
//!   K   = the password, if it is exactly 16 bytes; else AES-CMAC(0^128, password)
//!
//!   U1  = AES-CMAC(K, salt || INT(i))        INT(i): i as 4 bytes, big-endian
//!   Uj  = AES-CMAC(K, U(j-1))                j = 2 .. iterations
//!   Ti  = U1 XOR U2 XOR ... XOR U_iterations
//!
//!   output = T1 || T2 || ...                 cut to the length asked for
//! ```
//!
//! The XOR means every step of the chain is needed: nobody can jump to the
//! last value and skip the work.
//!
//! # Use
//!
//! ```
//! use coding_adventures_pbkdf2_aes_cmac::derive;
//!
//! let salt = b"an example salt";
//! let mut key = [0u8; 16];
//! derive(b"correct horse", salt, 16_384, &mut key).unwrap();
//! assert_ne!(key, [0u8; 16]);
//! ```
//!
//! The output goes into the caller's array, so the caller decides where the key
//! lives and wipes it.
//!
//! # A property of RFC 4615 to know about
//!
//! A password that is not 16 bytes long is first turned into 16 bytes. So such
//! a password and that 16-byte value derive the same key. This is how the PRF
//! is defined; it is not a fault here, and it is not practical to exploit
//! without already knowing the password.
//!
//! # Constant time
//!
//! See the crate README, "Constant-time statement". In short: **unreviewed**.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

use core::fmt;

use coding_adventures_aes_cmac::{aes_cmac, AesCmac, KEY_LEN, TAG_LEN};
use coding_adventures_zeroize::Zeroizing;

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

/// A deliberate defect, for the unit tests: `false` in every build but theirs.
macro_rules! flawed {
    ($name:ident) => {{
        #[cfg(test)]
        let on = crate::flaws::current().$name;
        #[cfg(not(test))]
        let on = false;
        on
    }};
}

#[cfg(test)]
mod flaws;
#[cfg(test)]
mod property_tests;

#[allow(dead_code, missing_docs)]
#[rustfmt::skip]
pub mod capabilities;

/// The fewest iterations accepted: the minimum RFC 8018 section 4.2
/// recommends. It is a floor, not advice; a protocol's own number, or a much
/// larger one, is usually right.
pub const MIN_ITERATIONS: u32 = 1_000;
/// The most iterations accepted, so that a number read from a file or a peer
/// cannot keep the device busy without end.
pub const MAX_ITERATIONS: u32 = 10_000_000;
/// The longest password accepted, in bytes.
pub const MAX_PASSWORD_LEN: usize = 1024;
/// The shortest salt accepted: eight octets (RFC 8018 section 4.1).
pub const MIN_SALT_LEN: usize = 8;
/// The longest salt accepted, in bytes.
pub const MAX_SALT_LEN: usize = 1024;
/// The most bytes derived by one call: four blocks. Each block costs the whole
/// iteration count again, to the defender; an attacker who only needs the first
/// block pays it once. Ask for one key, and expand it with a KDF if more is
/// needed.
pub const MAX_OUTPUT_LEN: usize = 64;

/// Why nothing was derived. No variant carries any input.
///
/// When [`derive()`] returns one of these it has not written to the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pbkdf2Error {
    /// The password has no bytes.
    EmptyPassword,
    /// The password is longer than [`MAX_PASSWORD_LEN`].
    PasswordTooLong,
    /// The salt is shorter than [`MIN_SALT_LEN`].
    SaltTooShort,
    /// The salt is longer than [`MAX_SALT_LEN`].
    SaltTooLong,
    /// Fewer than [`MIN_ITERATIONS`].
    TooFewIterations,
    /// More than [`MAX_ITERATIONS`].
    TooManyIterations,
    /// The output has no room for any byte.
    EmptyOutput,
    /// The output is longer than [`MAX_OUTPUT_LEN`].
    OutputTooLong,
}

impl fmt::Display for Pbkdf2Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::EmptyPassword => "PBKDF2: empty password",
            Self::PasswordTooLong => "PBKDF2: password too long",
            Self::SaltTooShort => "PBKDF2: salt too short",
            Self::SaltTooLong => "PBKDF2: salt too long",
            Self::TooFewIterations => "PBKDF2: too few iterations",
            Self::TooManyIterations => "PBKDF2: too many iterations",
            Self::EmptyOutput => "PBKDF2: empty output",
            Self::OutputTooLong => "PBKDF2: output too long",
        })
    }
}

impl core::error::Error for Pbkdf2Error {}

/// Fill `out` with key material derived from `password` and `salt`.
///
/// Every limit is checked first; on an error `out` is left as it was, so the
/// result must be looked at before `out` is used as a key.
pub fn derive(
    password: &[u8],
    salt: &[u8],
    iterations: u32,
    out: &mut [u8],
) -> Result<(), Pbkdf2Error> {
    if flawed!(writes_before_checking) {
        out.fill(0xa5);
    }
    check(password.len(), salt.len(), iterations, out.len())?;
    fill(password, salt, iterations, out);
    Ok(())
}

/// The limits, on lengths and the iteration count only: all public.
fn check(
    password_len: usize,
    salt_len: usize,
    iterations: u32,
    out_len: usize,
) -> Result<(), Pbkdf2Error> {
    let floor = if flawed!(floor_ignored) {
        0
    } else {
        MIN_ITERATIONS
    };
    let (most_password, most_salt, most_iterations, most_out) = if flawed!(ceilings_ignored) {
        (usize::MAX, usize::MAX, u32::MAX, usize::MAX)
    } else {
        (
            MAX_PASSWORD_LEN,
            MAX_SALT_LEN,
            MAX_ITERATIONS,
            MAX_OUTPUT_LEN,
        )
    };
    if password_len == 0 {
        Err(Pbkdf2Error::EmptyPassword)
    } else if password_len > most_password {
        Err(Pbkdf2Error::PasswordTooLong)
    } else if salt_len < MIN_SALT_LEN {
        Err(Pbkdf2Error::SaltTooShort)
    } else if salt_len > most_salt {
        Err(Pbkdf2Error::SaltTooLong)
    } else if iterations < floor {
        Err(Pbkdf2Error::TooFewIterations)
    } else if iterations > most_iterations {
        Err(Pbkdf2Error::TooManyIterations)
    } else if out_len == 0 {
        Err(Pbkdf2Error::EmptyOutput)
    } else if out_len > most_out {
        Err(Pbkdf2Error::OutputTooLong)
    } else {
        Ok(())
    }
}

/// The key of the PRF (RFC 4615 section 3): a 16-byte password as it is, any
/// other CMAC'd under the zero key. PBKDF2 uses one key for every call, so this
/// is done once rather than inside each call.
fn prf_key(password: &[u8]) -> Zeroizing<[u8; KEY_LEN]> {
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    let as_is = if flawed!(always_derives_the_key) {
        None
    } else {
        <&[u8; KEY_LEN]>::try_from(password).ok()
    };
    match as_is {
        Some(exact) => key.copy_from_slice(exact),
        None => *key = aes_cmac(&[0u8; KEY_LEN], password),
    }
    key
}

/// The algorithm itself, with no limits: [`derive()`] checks them, and only it
/// and the unit tests (which need tiny iteration counts) call this.
fn fill(password: &[u8], salt: &[u8], iterations: u32, out: &mut [u8]) {
    let key = prf_key(password);
    let first: u32 = if flawed!(index_from_zero) { 0 } else { 1 };
    let rounds = if flawed!(one_round_short) {
        iterations - 1
    } else {
        iterations
    };
    for (index, chunk) in (first..).zip(out.chunks_mut(TAG_LEN)) {
        if flawed!(drops_the_partial_block) && chunk.len() < TAG_LEN {
            continue;
        }
        // U1 = PRF(salt || INT(i)).
        let mut mac = AesCmac::new(&key);
        mac.update(salt);
        mac.update(&index.to_be_bytes());
        let mut u = Zeroizing::new(mac.finalize());
        let mut t = Zeroizing::new(*u);
        // Uj = PRF(U(j-1)), each XORed into T.
        for _ in 1..rounds {
            *u = aes_cmac(&key, &u[..]);
            if flawed!(keeps_only_the_last) {
                *t = *u;
            } else {
                t.iter_mut().zip(u.iter()).for_each(|(a, b)| *a ^= b);
            }
        }
        chunk.copy_from_slice(&t[..chunk.len()]);
    }
}
