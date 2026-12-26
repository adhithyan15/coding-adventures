//! AES key wrap (RFC 3394; NIST SP 800-38F, "KW"): encrypting one key under
//! another, so that it can travel or be stored.
//!
//! Wi-Fi, for example, sends the group key to a station this way, under a key
//! the two already share.
//!
//! # How it works
//!
//! The key data is cut into 8-byte units `R1..Rn`. Beside them sits one more
//! 8-byte value `A`, which starts as the fixed pattern `A6 A6 A6 A6 A6 A6 A6
//! A6`. Each step encrypts `A` together with one unit, keeps the low half as
//! the new unit and the high half, XORed with the step number, as the new `A`:
//!
//! ```text
//!   for j in 0..6, i in 1..=n:
//!       B  = AES-128(K, A | Ri)
//!       A  = high half of B  XOR  t        (t = n*j + i)
//!       Ri = low half of B
//!   output  A | R1 | ... | Rn              (one unit longer than the input)
//! ```
//!
//! Six passes over all units make every output byte depend on every input byte.
//!
//! Unwrapping runs the steps backwards with the inverse cipher. It must end
//! with `A` equal to the fixed pattern again. That is the whole **integrity
//! check**: a wrong key, or one changed bit, ends somewhere else, and then
//! nothing is released.
//!
//! # What it is not
//!
//! Key wrap is deterministic: the same key data under the same key gives the
//! same output, so an observer sees when a key is sent again. It has no nonce
//! and no associated data. It is for keys, not for general messages. Key wrap
//! *with padding* (RFC 5649) is not here: the key data must already be a whole
//! number of units.
//!
//! # Constant time
//!
//! See the crate README, "Constant-time statement". In short: **unreviewed**.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

use coding_adventures_aes::{aes128_decrypt_block_fixed, aes128_encrypt_block_fixed};
use coding_adventures_ct_compare::ct_eq_fixed;
use coding_adventures_zeroize::{Zeroize, Zeroizing};
use core::fmt;

/// `true` while a unit test has switched a deliberate defect on, so that it can
/// show that a property would notice it. Outside `cfg(test)` it is `false`.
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

// Generated from the manifest and not edited by hand.
/// The generated witness that this crate asks for no capability.
#[allow(dead_code)]
#[rustfmt::skip]
pub mod capabilities;

/// Bytes in the key-encryption key.
pub const KEY_LEN: usize = 16;
/// Bytes in one unit of key data (a "semiblock").
pub const UNIT: usize = 8;
/// The fewest units of key data: 16 bytes.
pub const MIN_UNITS: u64 = 2;
/// The most units of key data (SP 800-38F table 1).
pub const MAX_UNITS: u64 = (1 << 54) - 1;

/// The integrity check value `A` starts as (RFC 3394 section 2.2.3.1).
const CHECK: [u8; UNIT] = [0xa6; UNIT];

/// Why a call was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyWrapError {
    /// The input is not a whole number of units, or has too few or too many.
    InputLength,
    /// The output buffer is not exactly the size of the result.
    OutputLength,
    /// Unwrapping did not end with the check value: the wrong key, or the
    /// wrapped bytes were changed. The output buffer holds only zeros.
    Integrity,
}

impl fmt::Display for KeyWrapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InputLength => "AES key wrap input length",
            Self::OutputLength => "AES key wrap output length",
            Self::Integrity => "AES key unwrap integrity check failed",
        })
    }
}

impl core::error::Error for KeyWrapError {}

/// How many units of key data `bytes` bytes are, if key wrap takes that many.
/// `bytes` is a `u64` so that the upper limit can be tested without a buffer
/// that large.
fn units(bytes: u64) -> Result<u64, KeyWrapError> {
    let units = bytes / UNIT as u64;
    let whole = bytes.is_multiple_of(UNIT as u64) || flawed!(partial_units_accepted);
    let fewest = if flawed!(one_unit_accepted) {
        1
    } else {
        MIN_UNITS
    };
    if !whole || !(fewest..=MAX_UNITS).contains(&units) {
        return Err(KeyWrapError::InputLength);
    }
    Ok(units)
}

/// A key-encryption key.
///
/// The key is wiped when this is dropped. It is not `Clone`, and `Debug` shows
/// nothing of it.
///
/// ```compile_fail,E0599
/// let kw = coding_adventures_aes_keywrap::AesKw::new(&[0; 16]);
/// let copy = kw.clone();
/// ```
pub struct AesKw {
    key: Zeroizing<[u8; KEY_LEN]>,
}

impl fmt::Debug for AesKw {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if flawed!(debug_shows_the_key) {
            return write!(f, "AesKw({:?})", *self.key);
        }
        f.write_str("AesKw(..)")
    }
}

impl AesKw {
    /// Hold a key-encryption key. The caller's array stays the caller's to
    /// wipe.
    #[must_use]
    pub fn new(key: &[u8; KEY_LEN]) -> Self {
        let mut own = Zeroizing::new([0u8; KEY_LEN]);
        own.copy_from_slice(key);
        Self { key: own }
    }

    /// Wrap `plain` (16 bytes or more, a multiple of 8) into `wrapped`, which
    /// must be exactly 8 bytes longer. On an error nothing is written.
    pub fn wrap(&self, plain: &[u8], wrapped: &mut [u8]) -> Result<(), KeyWrapError> {
        units(plain.len() as u64)?;
        if wrapped.len() != plain.len() + UNIT {
            return Err(KeyWrapError::OutputLength);
        }
        let (head, body) = wrapped.split_at_mut(UNIT);
        body.copy_from_slice(plain);

        let mut a = Zeroizing::new(CHECK);
        let mut block = Zeroizing::new([0u8; 2 * UNIT]);
        let mut out = Zeroizing::new([0u8; 2 * UNIT]);
        let passes = if flawed!(one_pass) { 1 } else { 6 };
        let mut t = 0u64;
        for _ in 0..passes {
            for unit in body.chunks_mut(UNIT) {
                t += 1;
                block[..UNIT].copy_from_slice(&a[..]);
                block[UNIT..].copy_from_slice(unit);
                aes128_encrypt_block_fixed(&block, &self.key, &mut out);
                a.copy_from_slice(&out[..UNIT]);
                xor_step(&mut a, t);
                unit.copy_from_slice(&out[UNIT..]);
            }
        }
        head.copy_from_slice(&a[..]);
        Ok(())
    }

    /// Unwrap `wrapped` (24 bytes or more, a multiple of 8) into `plain`, which
    /// must be exactly 8 bytes shorter.
    ///
    /// On [`KeyWrapError::Integrity`] the whole of `plain` is zero: no
    /// unwrapped byte is released. On a length error nothing is written.
    /// Unverified plaintext sits in `plain` while the call runs and all of it
    /// is zeroed on a refusal, so its previous contents are lost.
    pub fn unwrap(&self, wrapped: &[u8], plain: &mut [u8]) -> Result<(), KeyWrapError> {
        let n = units((wrapped.len() as u64).saturating_sub(UNIT as u64))?;
        if plain.len() != wrapped.len() - UNIT {
            return Err(KeyWrapError::OutputLength);
        }
        let (head, body) = wrapped.split_at(UNIT);
        plain.copy_from_slice(body);

        let mut a = Zeroizing::new([0u8; UNIT]);
        a.copy_from_slice(head);
        let mut block = Zeroizing::new([0u8; 2 * UNIT]);
        let mut out = Zeroizing::new([0u8; 2 * UNIT]);
        let mut t = 6 * n;
        for _ in 0..6 {
            for unit in plain.chunks_mut(UNIT).rev() {
                xor_step(&mut a, t);
                t -= 1;
                block[..UNIT].copy_from_slice(&a[..]);
                block[UNIT..].copy_from_slice(unit);
                aes128_decrypt_block_fixed(&block, &self.key, &mut out);
                a.copy_from_slice(&out[..UNIT]);
                unit.copy_from_slice(&out[UNIT..]);
            }
        }

        let mut good = ct_eq_fixed(&a, &CHECK);
        if flawed!(compares_first_byte_only) {
            good = a[0] == CHECK[0];
        }
        if good {
            Ok(())
        } else {
            // All of it; the unit-test defect wipes none.
            let wipe = if flawed!(releases_on_failure) {
                0
            } else {
                plain.len()
            };
            plain[..wipe].zeroize();
            Err(KeyWrapError::Integrity)
        }
    }
}

/// `A = A XOR t`, with `t` as 8 bytes, most significant first.
fn xor_step(a: &mut [u8; UNIT], t: u64) {
    let t = if flawed!(step_one_byte) { t & 0xff } else { t };
    for (byte, with) in a.iter_mut().zip(t.to_be_bytes()) {
        *byte ^= with;
    }
}
