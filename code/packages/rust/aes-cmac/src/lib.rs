//! AES-CMAC: a message authentication code built from the AES-128 block cipher
//! (RFC 4493, which is CMAC of NIST SP 800-38B with AES-128).
//!
//! A *MAC* is a short tag that only a holder of the key can compute. The sender
//! attaches it to a message; the receiver computes it again and compares. A
//! changed message, or a sender without the key, gives a different tag.
//!
//! # How it works
//!
//! The message is cut into 16-byte blocks. Each block is XORed into a running
//! value, which is then encrypted (this chaining is called CBC-MAC):
//!
//! ```text
//!   X0 = 0^128
//!   Xi = AES-128(K, X(i-1) XOR Mi)        for every block but the last
//!   T  = AES-128(K, X(n-1) XOR Mlast)     the tag
//! ```
//!
//! Plain CBC-MAC is forgeable when messages have different lengths, so CMAC
//! changes the **last** block with one of two secret *subkeys* (RFC 4493
//! section 2.4):
//!
//! | last block | `Mlast` |
//! |---|---|
//! | exactly 16 bytes | `Mn XOR K1` |
//! | shorter, or the message is empty | `(Mn, then 0x80, then zeros) XOR K2` |
//!
//! `K1` and `K2` come from the key (section 2.3): encrypt the zero block to get
//! `L`, then "double" it once for `K1` and twice for `K2`.
//!
//! # Streaming
//!
//! [`AesCmac`] takes the message in pieces and holds 48 bytes of state whatever
//! the message length: the key, the running value and one block. A full block
//! is only encrypted once more input arrives, because until then it may be the
//! last one.
//!
//! # Constant time
//!
//! See the crate README, "Constant-time statement". In short: **unreviewed**.
//!
//! # Limits the caller keeps
//!
//! SP 800-38B appendix B recommends at most 2^48 messages per key, and
//! appendix A that a system limit failed verifications. CMAC does not stop
//! replay (appendix C): put a counter or nonce in the message.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

use coding_adventures_aes::aes128_encrypt_block_fixed;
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

/// Bytes in a key.
pub const KEY_LEN: usize = 16;
/// Bytes in a full tag, and in an AES block.
pub const TAG_LEN: usize = 16;
/// The shortest truncated tag accepted: 64 bits (RFC 4493 section 2.4,
/// SP 800-38B appendix A.2).
pub const MIN_TAG_LEN: usize = 8;

/// The constant of SP 800-38B section 5.3 for a 128-bit block: what reducing by
/// `x^128 + x^7 + x^2 + x + 1` leaves in the low byte.
const RB: u8 = 0x87;

/// Why a tag was not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmacError {
    /// The tag is not the one this key gives for this message.
    TagMismatch,
}

impl fmt::Display for CmacError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AES-CMAC tag mismatch")
    }
}

impl core::error::Error for CmacError {}

/// A CMAC computation in progress.
///
/// The key and the intermediate values are wiped when this is dropped. It is
/// not `Clone`, and `Debug` shows nothing of its contents.
///
/// ```compile_fail,E0599
/// let mac = coding_adventures_aes_cmac::AesCmac::new(&[0; 16]);
/// let copy = mac.clone();
/// ```
pub struct AesCmac {
    key: Zeroizing<[u8; KEY_LEN]>,
    /// `X` in the diagram above.
    chain: Zeroizing<[u8; TAG_LEN]>,
    /// Input not yet encrypted: it may still turn out to be the last block.
    pending: Zeroizing<[u8; TAG_LEN]>,
    /// How many bytes of `pending` are message, 0 to 16.
    filled: usize,
}

impl fmt::Debug for AesCmac {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if flawed!(debug_shows_the_key) {
            return write!(f, "AesCmac({:?})", *self.key);
        }
        f.write_str("AesCmac(..)")
    }
}

fn xor_into(target: &mut [u8; TAG_LEN], other: &[u8; TAG_LEN]) {
    for (byte, with) in target.iter_mut().zip(other) {
        *byte ^= with;
    }
}

/// Multiply by `x` in GF(2^128): shift the block left one bit, and if a bit
/// fell off the top, XOR [`RB`] into the bottom. The "if" is a mask, not a
/// branch, because the block is secret.
///
/// ```text
///   msb = 0:  dbl(v) = v << 1
///   msb = 1:  dbl(v) = (v << 1) XOR 0x00..0087
/// ```
fn double(block: &mut [u8; TAG_LEN]) {
    let mut carry = 0u8;
    for byte in block.iter_mut().rev() {
        let next = *byte >> 7;
        *byte = (*byte << 1) | carry;
        carry = next;
    }
    let mut mask = 0u8.wrapping_sub(carry);
    if flawed!(reduction_always) {
        mask = 0xff;
    }
    block[TAG_LEN - 1] ^= RB & mask;
}

impl AesCmac {
    /// Start a computation under `key`. The caller's array stays the caller's
    /// to wipe.
    pub fn new(key: &[u8; KEY_LEN]) -> Self {
        let mut own = Zeroizing::new([0u8; KEY_LEN]);
        own.copy_from_slice(key);
        Self {
            key: own,
            chain: Zeroizing::new([0u8; TAG_LEN]),
            pending: Zeroizing::new([0u8; TAG_LEN]),
            filled: 0,
        }
    }

    /// `X = AES-128(K, X XOR block)`.
    fn absorb(chain: &mut [u8; TAG_LEN], block: &[u8; TAG_LEN], key: &[u8; KEY_LEN]) {
        let mut input = Zeroizing::new(*chain);
        xor_into(&mut input, block);
        aes128_encrypt_block_fixed(&input, key, chain);
    }

    /// Add the next piece of the message. Any split of a message into pieces
    /// gives the same tag.
    pub fn update(&mut self, mut data: &[u8]) {
        while !data.is_empty() {
            // More input exists, so a full pending block is not the last one.
            let full = self.filled == TAG_LEN;
            if full {
                Self::absorb(&mut self.chain, &self.pending, &self.key);
                self.filled = 0;
            }
            if flawed!(new_piece_overwrites) && !full && self.filled != 0 {
                self.filled = 0;
            }
            let take = (TAG_LEN - self.filled).min(data.len());
            let (now, rest) = data.split_at(take);
            self.pending[self.filled..self.filled + take].copy_from_slice(now);
            self.filled += take;
            data = rest;
        }
    }

    /// Finish and write the tag into `tag`.
    fn finish_into(mut self, tag: &mut [u8; TAG_LEN]) {
        // Subkey generation (RFC 4493 section 2.3).
        let mut subkey = Zeroizing::new([0u8; TAG_LEN]);
        aes128_encrypt_block_fixed(&[0u8; TAG_LEN], &self.key, &mut subkey);
        double(&mut subkey); // K1

        let complete = self.filled == TAG_LEN || (flawed!(empty_is_complete) && self.filled == 0);
        if !complete {
            double(&mut subkey); // K2
                                 // Padding: one 1 bit, then zeros. Bytes past `filled` may hold the
                                 // previous block, so they are all written.
            self.pending[self.filled] = 0x80;
            if !flawed!(stale_padding) {
                self.pending[self.filled + 1..].zeroize();
            }
        }
        xor_into(&mut self.pending, &subkey);
        Self::absorb(&mut self.chain, &self.pending, &self.key);
        tag.copy_from_slice(&self.chain[..]);
    }

    /// Finish and return the full 16-byte tag.
    #[must_use]
    pub fn finalize(self) -> [u8; TAG_LEN] {
        let mut tag = [0u8; TAG_LEN];
        self.finish_into(&mut tag);
        tag
    }

    /// Finish and compare with a received full tag, in constant time.
    pub fn verify(self, tag: &[u8; TAG_LEN]) -> Result<(), CmacError> {
        self.verify_truncated(tag)
    }

    /// Finish and compare with a received tag cut to its first `N` bytes.
    ///
    /// `N` is part of the type, so the length is fixed by the protocol and
    /// never taken from the message: a receiver that expects 16 bytes cannot be
    /// talked into checking 8. Turn a received slice into the array with
    /// `try_into`, which is the length check. `N` below 8 or above 16 does not
    /// compile:
    ///
    /// ```compile_fail,E0080
    /// let mac = coding_adventures_aes_cmac::AesCmac::new(&[0; 16]);
    /// let _ = mac.verify_truncated(&[0u8; 4]);
    /// ```
    pub fn verify_truncated<const N: usize>(self, tag: &[u8; N]) -> Result<(), CmacError> {
        const { assert!(N >= MIN_TAG_LEN && N <= TAG_LEN, "tag length") };
        let mut full = Zeroizing::new([0u8; TAG_LEN]);
        self.finish_into(&mut full);
        let mut expected = Zeroizing::new([0u8; N]);
        // Truncation keeps the most significant bytes (RFC 4493 section 2.1).
        let from = if flawed!(truncates_the_tail) {
            TAG_LEN - N
        } else {
            0
        };
        expected.copy_from_slice(&full[from..from + N]);
        let mut equal = ct_eq_fixed(&expected, tag);
        if flawed!(compares_first_byte_only) {
            equal = expected[0] == tag[0];
        }
        if equal {
            Ok(())
        } else {
            Err(CmacError::TagMismatch)
        }
    }
}

/// The AES-CMAC tag of a whole message.
#[must_use]
pub fn aes_cmac(key: &[u8; KEY_LEN], message: &[u8]) -> [u8; TAG_LEN] {
    let mut mac = AesCmac::new(key);
    mac.update(message);
    mac.finalize()
}

/// Check the full tag of a whole message, in constant time.
pub fn aes_cmac_verify(
    key: &[u8; KEY_LEN],
    message: &[u8],
    tag: &[u8; TAG_LEN],
) -> Result<(), CmacError> {
    let mut mac = AesCmac::new(key);
    mac.update(message);
    mac.verify(tag)
}

/// AES-CMAC-PRF-128 (RFC 4615): CMAC as a pseudo-random function that takes a
/// key of any length. A 16-byte key is used as it is; any other is first
/// CMAC'd under the zero key. The key's **length** is treated as public.
#[must_use]
pub fn aes_cmac_prf_128(variable_key: &[u8], message: &[u8]) -> [u8; TAG_LEN] {
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    match <&[u8; KEY_LEN]>::try_from(variable_key) {
        Ok(exact) if !flawed!(prf_always_derives) => key.copy_from_slice(exact),
        _ => {
            let mut derive = AesCmac::new(&[0u8; KEY_LEN]);
            derive.update(variable_key);
            derive.finish_into(&mut key);
        }
    }
    aes_cmac(&key, message)
}
