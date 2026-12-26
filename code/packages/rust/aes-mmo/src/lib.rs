//! AES-MMO: a hash function built from the AES-128 block cipher, as Zigbee uses
//! it to derive keys (the Matyas-Meyer-Oseas construction).
//!
//! A *hash* turns any message into a short fingerprint. A block cipher becomes
//! one by using the fingerprint so far as the key, encrypting the next block of
//! the message under it, and XORing the block back in:
//!
//! ```text
//!   H0 = 0^128
//!   Hj = AES-128(key = H(j-1), Mj) XOR Mj
//! ```
//!
//! The XOR (the *feed-forward*) is what makes it one-way: without it, anyone
//! could decrypt the last step and walk backwards.
//!
//! # Padding
//!
//! The message is made a whole number of blocks by appending one `1` bit, then
//! zeros, then its own length in bits, so that two different messages never pad
//! to the same blocks. There are two forms:
//!
//! | message | tail of the last block |
//! |---|---|
//! | shorter than 2^16 bits (8192 bytes) | length in 16 bits |
//! | 2^16 up to 2^32 - 1 bits | length in 32 bits, then 16 zero bits |
//!
//! Longer messages (2^29 bytes or more) are refused. When the `1` bit leaves no
//! room for the tail, the padding runs into one more block.
//!
//! # Keyed hash
//!
//! [`keyed_hash`] is HMAC (FIPS 198-1) over this hash, with a block of 16 bytes:
//!
//! ```text
//!   K0  = key padded with zeros to 16 bytes   (a longer key is hashed first)
//!   out = H( (K0 XOR 0x5c..) || H( (K0 XOR 0x36..) || message ) )
//! ```
//!
//! # Install codes
//!
//! See [`InstallCode`].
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

use coding_adventures_aes::aes128_encrypt_block_fixed;
use coding_adventures_ct_compare::ct_eq_fixed;
use coding_adventures_zeroize::Zeroizing;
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

/// Bytes in a digest, a keyed hash, a link key and a block.
pub const DIGEST_LEN: usize = 16;
/// The longest message: its length in bits must fit in 32 bits.
pub const MAX_MESSAGE_LEN: u64 = (1 << 29) - 1;
/// The longest install code with its CRC.
pub const MAX_INSTALL_CODE_LEN: usize = 18;

/// From this many bytes (2^16 bits) on, the padding takes its long form.
const LONG_FORM_FROM: u64 = 1 << 13;

/// Why a hash could not be given, or a value was not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MmoError {
    /// The message is longer than [`MAX_MESSAGE_LEN`] bytes.
    MessageTooLong,
    /// The keyed hash is not the one this key gives for this message.
    TagMismatch,
}

impl fmt::Display for MmoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MessageTooLong => "AES-MMO message too long",
            Self::TagMismatch => "AES-MMO keyed hash mismatch",
        })
    }
}

impl core::error::Error for MmoError {}

/// A hash computation in progress.
///
/// It takes the message in pieces and holds one state and one block, both wiped
/// on drop. It is not `Clone`, and `Debug` shows nothing of its contents.
///
/// ```compile_fail,E0599
/// let hash = coding_adventures_aes_mmo::AesMmo::new();
/// let copy = hash.clone();
/// ```
pub struct AesMmo {
    /// `H` in the diagram above, and the key of the next step.
    state: Zeroizing<[u8; DIGEST_LEN]>,
    /// Bytes of a block that is not yet full.
    pending: Zeroizing<[u8; DIGEST_LEN]>,
    /// How many bytes of `pending` are filled, 0 to 15.
    filled: usize,
    /// Message bytes so far.
    length: u64,
}

impl fmt::Debug for AesMmo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if flawed!(debug_shows_secrets) {
            return write!(f, "AesMmo({:?})", *self.pending);
        }
        f.write_str("AesMmo(..)")
    }
}

impl Default for AesMmo {
    fn default() -> Self {
        Self::new()
    }
}

impl AesMmo {
    /// Start a hash.
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: Zeroizing::new([0; DIGEST_LEN]),
            pending: Zeroizing::new([0; DIGEST_LEN]),
            filled: 0,
            length: 0,
        }
    }

    /// Add the next piece of the message. Any split of a message into pieces
    /// gives the same hash. A message that grows too long is reported by
    /// [`AesMmo::finalize`].
    pub fn update(&mut self, data: &[u8]) {
        self.length = self.length.saturating_add(data.len() as u64);
        if flawed!(new_piece_overwrites) {
            self.filled = 0;
        }
        self.push(data);
    }

    /// Take bytes into blocks, message or padding alike.
    fn push(&mut self, mut data: &[u8]) {
        while !data.is_empty() {
            let take = (DIGEST_LEN - self.filled).min(data.len());
            let (now, rest) = data.split_at(take);
            self.pending[self.filled..self.filled + take].copy_from_slice(now);
            self.filled += take;
            data = rest;
            if self.filled == DIGEST_LEN {
                self.compress();
            }
        }
    }

    /// `H = AES-128(H, block) XOR block`.
    fn compress(&mut self) {
        let key = Zeroizing::new(*self.state);
        aes128_encrypt_block_fixed(&self.pending, &key, &mut self.state);
        if !flawed!(no_feed_forward) {
            for (byte, with) in self.state.iter_mut().zip(self.pending.iter()) {
                *byte ^= with;
            }
        }
        self.filled = 0;
    }

    /// Pad, and give the hash. The result of hashing a secret is a secret; the
    /// caller wipes it.
    pub fn finalize(self) -> Result<[u8; DIGEST_LEN], MmoError> {
        Ok(*self.checked_finish()?)
    }

    /// [`AesMmo::finalize`] with the result still in a wipe-on-drop buffer, for
    /// the uses inside this crate where it is key material.
    fn checked_finish(self) -> Result<Zeroizing<[u8; DIGEST_LEN]>, MmoError> {
        if self.length > MAX_MESSAGE_LEN && !flawed!(length_unchecked) {
            return Err(MmoError::MessageTooLong);
        }
        Ok(self.finish())
    }

    /// Pad and finish a message already known to be short enough.
    fn finish(mut self) -> Zeroizing<[u8; DIGEST_LEN]> {
        let bits = (self.length << 3) as u32;
        let long = self.length >= LONG_FORM_FROM && !flawed!(always_short_length);
        // Where the length starts inside the last block.
        let length_at = if long { 10 } else { 14 };

        self.push(&[0x80]);
        if flawed!(no_extra_block) && self.filled > length_at {
            self.filled = length_at;
        }
        while self.filled != length_at {
            self.push(&[0]);
        }
        if long {
            self.push(&bits.to_be_bytes());
            self.push(&[0, 0]);
        } else {
            self.push(&(bits as u16).to_be_bytes());
        }
        Zeroizing::new(*self.state)
    }
}

/// The hash of a whole message.
pub fn aes_mmo_hash(message: &[u8]) -> Result<[u8; DIGEST_LEN], MmoError> {
    let mut hash = AesMmo::new();
    hash.update(message);
    hash.finalize()
}

/// HMAC over AES-MMO (FIPS 198-1 with a 16-byte block). The key's **length** is
/// treated as public. Zigbee keys are 16 bytes; a longer key is hashed first and
/// a shorter one is padded with zeros, as FIPS 198-1 says.
///
/// The result is often a key in its own right, so it is wiped on drop.
///
/// The longest message is [`MAX_MESSAGE_LEN`] - 16 bytes: the inner hash takes
/// the 16-byte padded key in front of the message. A longer one is
/// [`MmoError::MessageTooLong`].
pub fn keyed_hash(key: &[u8], message: &[u8]) -> Result<Zeroizing<[u8; DIGEST_LEN]>, MmoError> {
    let mut block = Zeroizing::new([0u8; DIGEST_LEN]);
    if key.len() <= DIGEST_LEN {
        block[..key.len()].copy_from_slice(key);
    } else if flawed!(long_key_truncated) {
        block.copy_from_slice(&key[..DIGEST_LEN]);
    } else {
        let mut hash = AesMmo::new();
        hash.update(key);
        block = hash.checked_finish()?;
    }

    let inner = one_pass(&block, 0x36, message)?;
    one_pass(&block, 0x5c, &inner[..])
}

/// `H( (K0 XOR pad) || message )`.
fn one_pass(
    block: &[u8; DIGEST_LEN],
    pad: u8,
    message: &[u8],
) -> Result<Zeroizing<[u8; DIGEST_LEN]>, MmoError> {
    let mut padded = Zeroizing::new(*block);
    for byte in padded.iter_mut() {
        *byte ^= pad;
    }
    let mut hash = AesMmo::new();
    hash.update(&padded[..]);
    hash.update(message);
    hash.checked_finish()
}

/// Check a received keyed hash, in constant time.
pub fn keyed_hash_verify(
    key: &[u8],
    message: &[u8],
    received: &[u8; DIGEST_LEN],
) -> Result<(), MmoError> {
    let expected = keyed_hash(key, message)?;
    let mut equal = ct_eq_fixed(&expected, received);
    if flawed!(compares_first_byte_only) {
        equal = expected[0] == received[0];
    }
    if equal {
        Ok(())
    } else {
        Err(MmoError::TagMismatch)
    }
}

/// Why an install code was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallCodeError {
    /// Not 8, 10, 14 or 18 bytes (code and CRC together).
    Length,
    /// The last two bytes are not the CRC of the others: mistyped or damaged.
    Crc,
}

impl fmt::Display for InstallCodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Length => "install code length",
            Self::Crc => "install code CRC mismatch",
        })
    }
}

impl core::error::Error for InstallCodeError {}

/// CRC-16/X-25: polynomial `0x1021` taken bit-reversed (`0x8408`), start value
/// `0xffff`, result inverted. The install code is secret, so the "if the low
/// bit is set" of the textbook loop is a mask here, not a branch.
fn crc16(data: &[u8]) -> u16 {
    let mut crc = 0xffff_u16;
    for byte in data {
        crc ^= u16::from(*byte);
        for _ in 0..8 {
            let mask = 0u16.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0x8408 & mask);
        }
    }
    !crc
}

/// An install code whose length and CRC have been checked.
///
/// A device that joins a Zigbee network shares a secret with the trust centre
/// beforehand: a random code of 6, 8, 12 or 16 bytes, usually printed on the
/// device, followed by two CRC bytes (low byte first) that catch typing errors.
/// Both sides hash the **whole** thing, CRC included, to get the link key:
///
/// ```text
/// | code: 6, 8, 12 or 16 bytes | CRC lo | CRC hi |
/// \_______________ AES-MMO ____________________/  =  link key
/// ```
///
/// The CRC is a check against mistakes, not against an attacker. The bytes are
/// wiped on drop and `Debug` does not show them.
pub struct InstallCode {
    bytes: Zeroizing<[u8; MAX_INSTALL_CODE_LEN]>,
    len: usize,
}

impl fmt::Debug for InstallCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if flawed!(debug_shows_secrets) {
            return write!(f, "InstallCode({:?})", *self.bytes);
        }
        f.write_str("InstallCode(..)")
    }
}

impl InstallCode {
    /// Take a code **with** its two CRC bytes. The caller's buffer stays the
    /// caller's to wipe.
    pub fn parse(code_and_crc: &[u8]) -> Result<Self, InstallCodeError> {
        let len = code_and_crc.len();
        let listed = matches!(len, 8 | 10 | 14 | 18);
        if !listed && !(flawed!(any_code_length) && (2..=MAX_INSTALL_CODE_LEN).contains(&len)) {
            return Err(InstallCodeError::Length);
        }
        let (code, crc) = code_and_crc.split_at(len - 2);
        let expected = crc16(code).to_le_bytes();
        let received = [crc[0], crc[1]];
        if !ct_eq_fixed(&expected, &received) && !flawed!(crc_ignored) {
            return Err(InstallCodeError::Crc);
        }
        let mut bytes = Zeroizing::new([0u8; MAX_INSTALL_CODE_LEN]);
        bytes[..len].copy_from_slice(code_and_crc);
        Ok(Self { bytes, len })
    }

    /// The preconfigured link key that this code gives: the hash of the code
    /// and its CRC.
    #[must_use]
    pub fn link_key(&self) -> Zeroizing<[u8; DIGEST_LEN]> {
        let mut len = self.len;
        if flawed!(link_key_without_crc) {
            len -= 2;
        }
        let mut hash = AesMmo::new();
        hash.update(&self.bytes[..len]);
        // At most 18 bytes, so there is no length to refuse.
        hash.finish()
    }
}
