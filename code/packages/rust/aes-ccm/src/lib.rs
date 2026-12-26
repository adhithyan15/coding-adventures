//! AES-CCM and CCM\*: encryption that also authenticates, built from the
//! AES-128 block cipher.
//!
//! CCM (RFC 3610; NIST SP 800-38C) takes a key, a **nonce** (a value used once
//! under that key), some *associated data* that travels in the clear (a frame
//! header) and a *payload*. It returns the payload encrypted and a short tag
//! over both. CCM\* (IEEE 802.15.4 annex B) is the same mode with two
//! additions: the tag may be empty, and numbered *security levels* say what is
//! encrypted.
//!
//! # How it works
//!
//! Two passes over the same data, both using only AES *encryption*.
//!
//! **1. The tag is a CBC-MAC** over a carefully formatted message:
//!
//! ```text
//!   B0:   flags | nonce (n bytes) | payload length (L = 15 - n bytes)
//!   then: length of the associated data | associated data | zeros to 16
//!   then: payload | zeros to 16
//!
//!   flags = 64 * (there is associated data) + 8 * ((M - 2) / 2) + (L - 1)
//!   X = 0;  for every block B:  X = AES(K, X XOR B);  T = first M bytes of X
//! ```
//!
//! Putting the lengths first is what stops one message being mistaken for
//! another.
//!
//! **2. Counter mode** encrypts the payload and the tag:
//!
//! ```text
//!   A_i = (L - 1) | nonce | i            (i in L bytes)
//!   S_i = AES(K, A_i)
//!   ciphertext = payload XOR S_1 S_2 ...
//!   sent tag   = T XOR first M bytes of S_0
//! ```
//!
//! With `M = 0` (CCM\* level 4) there is no first pass and no tag.
//!
//! # Opening
//!
//! The tag is over the plaintext, so checking it means decrypting first. This
//! crate decrypts into one temporary block at a time for that check, and writes
//! the plaintext into the caller's buffer only after the tag matched. A refused
//! message leaves the buffer as it was.
//!
//! # Nonces
//!
//! **Never use a nonce twice under one key.** Two messages encrypted with the
//! same nonce reveal the XOR of their plaintexts. The crate keeps no state
//! between calls and cannot check this.
//!
//! # The security level and the nonce
//!
//! CCM\* does not bind the security level by itself. **If one key is used at
//! more than one level, the nonce must encode the level**, as the IEEE
//! 802.15.4 nonce does (source address, frame counter, security level).
//! Otherwise a level 2 frame with header `H` and payload `P` also opens at
//! level 6 with header `H||P` and an empty payload: the first block, the
//! associated data and `S_0` are the same bytes, so the MIC is too. Levels 1
//! and 5, and 3 and 7, pair up the same way. Nothing is forged, but what was a
//! payload is now read as a header.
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
use coding_adventures_ct_compare::ct_eq;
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

/// Bytes in a key.
pub const KEY_LEN: usize = 16;
/// Bytes in a CCM\* nonce as IEEE 802.15.4 and Zigbee use it (`L` = 2).
pub const CCM_STAR_NONCE_LEN: usize = 13;
/// The shortest CCM nonce (`L` = 8).
pub const MIN_NONCE_LEN: usize = 7;
/// The longest CCM nonce (`L` = 2).
pub const MAX_NONCE_LEN: usize = 13;

const BLOCK: usize = 16;

/// Why a call did nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CcmError {
    /// The nonce is not 7 to 13 bytes.
    NonceLength,
    /// The payload does not fit the length field left by this nonce.
    PayloadTooLong,
    /// The MIC buffer is not the length the security level asks for.
    MicLength,
    /// The level has no MIC, so nothing can be opened and trusted; see
    /// `AesCcm::decrypt_unauthenticated` (feature `unauthenticated-decrypt`).
    Unauthenticated,
    /// The level has a MIC, so it is not decrypted without checking it; use
    /// [`AesCcm::open_level`]. Only the `unauthenticated-decrypt` feature's
    /// method returns this; the variant exists in every build, so that turning
    /// the feature on cannot break a `match`.
    LevelHasMic,
    /// The tag does not belong to this key, nonce and data.
    TagMismatch,
}

impl fmt::Display for CcmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NonceLength => "AES-CCM nonce length",
            Self::PayloadTooLong => "AES-CCM payload too long for the nonce length",
            Self::MicLength => "AES-CCM* MIC length",
            Self::Unauthenticated => "AES-CCM* level without authentication",
            Self::LevelHasMic => "AES-CCM* level has a MIC to check",
            Self::TagMismatch => "AES-CCM tag mismatch",
        })
    }
}

impl core::error::Error for CcmError {}

/// The IEEE 802.15.4 security levels that protect something. Level 0, no
/// security, is not an operation of this crate.
///
/// | level | bits | MIC bytes | header | payload |
/// |---|---|---|---|---|
/// | `Mic32`, `Mic64`, `Mic128` | 1, 2, 3 | 4, 8, 16 | authenticated | authenticated, clear |
/// | `Enc` | 4 | 0 | clear, **not** authenticated | encrypted, **not** authenticated |
/// | `EncMic32`, `EncMic64`, `EncMic128` | 5, 6, 7 | 4, 8, 16 | authenticated | encrypted and authenticated |
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecurityLevel {
    /// Level 1.
    Mic32,
    /// Level 2.
    Mic64,
    /// Level 3.
    Mic128,
    /// Level 4: encryption only. Anyone can change the message unnoticed.
    Enc,
    /// Level 5.
    EncMic32,
    /// Level 6.
    EncMic64,
    /// Level 7.
    EncMic128,
}

impl SecurityLevel {
    /// The level for the three-bit value on the air; `None` for 0 and for
    /// anything above 7. The level a frame *claims* must still be checked
    /// against local policy before it is used.
    #[must_use]
    pub const fn from_bits(bits: u8) -> Option<Self> {
        match bits {
            1 => Some(Self::Mic32),
            2 => Some(Self::Mic64),
            3 => Some(Self::Mic128),
            4 => Some(Self::Enc),
            5 => Some(Self::EncMic32),
            6 => Some(Self::EncMic64),
            7 => Some(Self::EncMic128),
            _ => None,
        }
    }

    /// Bytes of MIC.
    #[must_use]
    pub const fn mic_len(self) -> usize {
        match self {
            Self::Enc => 0,
            Self::Mic32 | Self::EncMic32 => 4,
            Self::Mic64 | Self::EncMic64 => 8,
            Self::Mic128 | Self::EncMic128 => 16,
        }
    }

    /// Whether the payload is encrypted.
    #[must_use]
    pub const fn encrypts(self) -> bool {
        matches!(
            self,
            Self::Enc | Self::EncMic32 | Self::EncMic64 | Self::EncMic128
        )
    }
}

/// A nonce and a payload length that fit each other. `n` is the nonce length.
fn check_lengths(n: usize, payload: u64) -> Result<(), CcmError> {
    if !(MIN_NONCE_LEN..=MAX_NONCE_LEN).contains(&n) {
        return Err(CcmError::NonceLength);
    }
    let l = 15 - n;
    // 2^(8L) - 1; with L = 8 that is every u64.
    let max = u64::MAX >> (64 - 8 * l);
    if payload > max && !flawed!(payload_length_unchecked) {
        return Err(CcmError::PayloadTooLong);
    }
    Ok(())
}

/// The prefix that carries the length of the associated data (SP 800-38C
/// appendix A.2.2). Returns the bytes and how many of them are used.
///
/// | length `a` | prefix |
/// |---|---|
/// | 0 | nothing |
/// | below 2^16 - 2^8 | `a` in 2 bytes |
/// | below 2^32 | `ff fe`, `a` in 4 bytes |
/// | otherwise | `ff ff`, `a` in 8 bytes |
fn aad_prefix(a: u64) -> ([u8; 10], usize) {
    let mut out = [0u8; 10];
    if a == 0 {
        (out, 0)
    } else if a < 0xff00 || (flawed!(short_form_for_long_data) && a <= 0xffff) {
        out[..2].copy_from_slice(&(a as u16).to_be_bytes());
        (out, 2)
    } else if a <= u64::from(u32::MAX) {
        out[..2].copy_from_slice(&[0xff, 0xfe]);
        out[2..6].copy_from_slice(&(a as u32).to_be_bytes());
        (out, 6)
    } else {
        out[..2].copy_from_slice(&[0xff, 0xff]);
        out[2..10].copy_from_slice(&a.to_be_bytes());
        (out, 10)
    }
}

/// `A_i`, the input whose encryption is keystream block `i`.
fn counter_block(nonce: &[u8], i: u64) -> [u8; BLOCK] {
    let l = 15 - nonce.len();
    let mut block = [0u8; BLOCK];
    block[0] = (l - 1) as u8;
    block[1..1 + nonce.len()].copy_from_slice(nonce);
    let bytes = i.to_be_bytes();
    let width = if flawed!(counter_one_byte) { 1 } else { l };
    block[BLOCK - width..].copy_from_slice(&bytes[8 - width..]);
    block
}

/// A CBC-MAC in progress: `X`, with the next `filled` bytes already XORed in.
struct CbcMac<'k> {
    key: &'k [u8; KEY_LEN],
    x: Zeroizing<[u8; BLOCK]>,
    filled: usize,
}

impl CbcMac<'_> {
    fn encrypt(&mut self) {
        let input = Zeroizing::new(*self.x);
        aes128_encrypt_block_fixed(&input, self.key, &mut self.x);
        self.filled = 0;
    }

    fn absorb(&mut self, data: &[u8]) {
        for byte in data {
            self.x[self.filled] ^= byte;
            self.filled += 1;
            if self.filled == BLOCK {
                self.encrypt();
            }
        }
    }

    /// Zero padding up to the block boundary: XOR with zero changes nothing, so
    /// only the encryption remains.
    fn pad(&mut self) {
        if self.filled != 0 {
            self.encrypt();
        }
    }
}

/// An AES-128 key ready for CCM and CCM\*.
///
/// Wiped when dropped. Not `Clone`, and `Debug` shows nothing of it.
///
/// ```compile_fail,E0599
/// let ccm = coding_adventures_aes_ccm::AesCcm::new(&[0; 16]);
/// let copy = ccm.clone();
/// ```
pub struct AesCcm {
    key: Zeroizing<[u8; KEY_LEN]>,
}

impl fmt::Debug for AesCcm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if flawed!(debug_shows_the_key) {
            return write!(f, "AesCcm({:?})", *self.key);
        }
        f.write_str("AesCcm(..)")
    }
}

/// What the data handed to [`AesCcm::tag`] is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Data {
    Plain,
    Encrypted,
}

impl AesCcm {
    /// Take a copy of `key`. The caller's array stays the caller's to wipe.
    #[must_use]
    pub fn new(key: &[u8; KEY_LEN]) -> Self {
        let mut own = Zeroizing::new([0u8; KEY_LEN]);
        own.copy_from_slice(key);
        Self { key: own }
    }

    /// `S_i`.
    fn keystream(&self, nonce: &[u8], i: u64) -> Zeroizing<[u8; BLOCK]> {
        let mut out = Zeroizing::new([0u8; BLOCK]);
        aes128_encrypt_block_fixed(&counter_block(nonce, i), &self.key, &mut out);
        out
    }

    /// Counter mode over `payload`, in place. Encrypts and decrypts alike.
    fn counter_mode(&self, nonce: &[u8], payload: &mut [u8]) {
        for (i, chunk) in payload.chunks_mut(BLOCK).enumerate() {
            let stream = self.keystream(nonce, i as u64 + 1);
            for (byte, key_byte) in chunk.iter_mut().zip(stream.iter()) {
                *byte ^= key_byte;
            }
        }
    }

    /// The tag as sent: `T XOR S_0`, of which the first `m` bytes count.
    ///
    /// The associated data is `aad[0]` followed by `aad[1]`. When `data` is
    /// encrypted it is decrypted one block at a time into a temporary, so that
    /// the plaintext exists nowhere else.
    fn tag(
        &self,
        nonce: &[u8],
        aad: [&[u8]; 2],
        data: &[u8],
        kind: Data,
        m: usize,
    ) -> Zeroizing<[u8; BLOCK]> {
        let l = 15 - nonce.len();
        let a = aad[0].len() as u64 + aad[1].len() as u64;

        let mut b0 = [0u8; BLOCK];
        let has_data = a != 0 || flawed!(data_flag_always_set);
        // `m` is 4 to 16 here: with no MIC there is no CBC-MAC at all.
        let m_field = (m - 2) / 2;
        b0[0] = (u8::from(has_data) << 6) | ((m_field as u8) << 3) | (l - 1) as u8;
        b0[1..1 + nonce.len()].copy_from_slice(nonce);
        b0[BLOCK - l..].copy_from_slice(&(data.len() as u64).to_be_bytes()[8 - l..]);

        let mut mac = CbcMac {
            key: &self.key,
            x: Zeroizing::new([0u8; BLOCK]),
            filled: 0,
        };
        mac.absorb(&b0);
        let (prefix, used) = aad_prefix(a);
        mac.absorb(&prefix[..used]);
        mac.absorb(aad[0]);
        mac.absorb(aad[1]);
        if !flawed!(no_padding_after_data) {
            mac.pad();
        }
        for (i, chunk) in data.chunks(BLOCK).enumerate() {
            let mut plain = Zeroizing::new([0u8; BLOCK]);
            plain[..chunk.len()].copy_from_slice(chunk);
            if kind == Data::Encrypted {
                let stream = self.keystream(nonce, i as u64 + 1);
                for (byte, key_byte) in plain.iter_mut().zip(stream.iter()).take(chunk.len()) {
                    *byte ^= key_byte;
                }
            }
            mac.absorb(&plain[..chunk.len()]);
        }
        mac.pad();

        let mut tag = mac.x;
        if !flawed!(tag_not_encrypted) {
            let s0 = self.keystream(nonce, 0);
            for (byte, key_byte) in tag.iter_mut().zip(s0.iter()) {
                *byte ^= key_byte;
            }
        }
        tag
    }

    /// Compare `received` with the tag for these inputs, in constant time.
    fn check(
        &self,
        nonce: &[u8],
        aad: [&[u8]; 2],
        data: &[u8],
        kind: Data,
        received: &[u8],
    ) -> Result<(), CcmError> {
        let expected = self.tag(nonce, aad, data, kind, received.len());
        let mut equal = ct_eq(&expected[..received.len()], received);
        if flawed!(compares_first_byte_only) {
            equal = expected[0] == received[0];
        }
        if equal {
            Ok(())
        } else {
            Err(CcmError::TagMismatch)
        }
    }

    /// CCM: encrypt `payload` in place and return the `M`-byte tag over it and
    /// `aad`.
    ///
    /// `M` is 4, 6, 8, 10, 12, 14 or 16; anything else does not compile:
    ///
    /// ```compile_fail,E0080
    /// let ccm = coding_adventures_aes_ccm::AesCcm::new(&[0; 16]);
    /// let _ = ccm.seal::<5>(&[0; 13], &[], &mut []);
    /// ```
    pub fn seal<const M: usize>(
        &self,
        nonce: &[u8],
        aad: &[u8],
        payload: &mut [u8],
    ) -> Result<[u8; M], CcmError> {
        const { assert!(M >= 4 && M <= 16 && M.is_multiple_of(2), "tag length") };
        check_lengths(nonce.len(), payload.len() as u64)?;
        let full = self.tag(nonce, [aad, &[]], payload, Data::Plain, M);
        self.counter_mode(nonce, payload);
        let mut tag = [0u8; M];
        tag.copy_from_slice(&full[..M]);
        Ok(tag)
    }

    /// CCM: check `tag` and, only if it matches, decrypt `payload` in place.
    /// On any error `payload` is unchanged.
    ///
    /// `M` is part of the type so that the length is fixed by the protocol and
    /// never by the message.
    ///
    /// ```compile_fail,E0080
    /// let ccm = coding_adventures_aes_ccm::AesCcm::new(&[0; 16]);
    /// let _ = ccm.open(&[0; 13], &[], &mut [], &[0; 2]);
    /// ```
    pub fn open<const M: usize>(
        &self,
        nonce: &[u8],
        aad: &[u8],
        payload: &mut [u8],
        tag: &[u8; M],
    ) -> Result<(), CcmError> {
        const { assert!(M >= 4 && M <= 16 && M.is_multiple_of(2), "tag length") };
        check_lengths(nonce.len(), payload.len() as u64)?;
        if flawed!(decrypts_before_checking) {
            self.counter_mode(nonce, payload);
            return self.check(nonce, [aad, &[]], payload, Data::Plain, tag);
        }
        self.check(nonce, [aad, &[]], payload, Data::Encrypted, tag)?;
        self.counter_mode(nonce, payload);
        Ok(())
    }

    /// CCM\*: protect a frame at `level`. `mic` must be `level.mic_len()` bytes;
    /// the payload is encrypted in place if the level encrypts.
    ///
    /// The level is not bound by the mode: a key used at more than one level
    /// needs the level in the nonce (crate docs, "The security level and the
    /// nonce").
    pub fn seal_level(
        &self,
        level: SecurityLevel,
        nonce: &[u8; CCM_STAR_NONCE_LEN],
        header: &[u8],
        payload: &mut [u8],
        mic: &mut [u8],
    ) -> Result<(), CcmError> {
        check_lengths(nonce.len(), payload.len() as u64)?;
        let m = level.mic_len();
        if mic.len() != m {
            return Err(CcmError::MicLength);
        }
        if m != 0 {
            let full = if level.encrypts() {
                self.tag(nonce, [header, &[]], payload, Data::Plain, m)
            } else {
                // MIC only: everything is associated data, nothing is payload.
                self.tag(nonce, [header, clear(payload)], &[], Data::Plain, m)
            };
            mic.copy_from_slice(&full[..m]);
        }
        if level.encrypts() {
            self.counter_mode(nonce, payload);
        }
        Ok(())
    }

    /// CCM\*: check `mic` and, only if it matches, decrypt `payload` in place if
    /// the level encrypts. On any error `payload` is unchanged.
    ///
    /// `level` must come from local policy, not only from the received frame.
    /// [`SecurityLevel::Enc`] is refused: it has no MIC to check.
    ///
    /// A matching MIC does not show which level the sender used, unless the
    /// nonce encodes the level; a key used at more than one level needs that
    /// (crate docs, "The security level and the nonce").
    pub fn open_level(
        &self,
        level: SecurityLevel,
        nonce: &[u8; CCM_STAR_NONCE_LEN],
        header: &[u8],
        payload: &mut [u8],
        mic: &[u8],
    ) -> Result<(), CcmError> {
        check_lengths(nonce.len(), payload.len() as u64)?;
        let m = level.mic_len();
        if m == 0 {
            if flawed!(open_accepts_no_mic) {
                self.counter_mode(nonce, payload);
                return Ok(());
            }
            return Err(CcmError::Unauthenticated);
        }
        if mic.len() != m {
            return Err(CcmError::MicLength);
        }
        if level.encrypts() {
            self.check(nonce, [header, &[]], payload, Data::Encrypted, mic)?;
            self.counter_mode(nonce, payload);
            Ok(())
        } else {
            self.check(nonce, [header, clear(payload)], &[], Data::Plain, mic)
        }
    }

    /// Level 4 decryption. **Nothing is verified:** an attacker can flip any
    /// bit of the result. Exists for interoperability; prefer a level with a
    /// MIC.
    ///
    /// Present only with the non-default cargo feature
    /// `unauthenticated-decrypt`. `level` must be [`SecurityLevel::Enc`]; any
    /// other is [`CcmError::LevelHasMic`] and nothing is written, so a frame
    /// that carries a MIC cannot be read here with the MIC ignored.
    ///
    /// [`AesCcm::seal_level`] at level 4 performs the same keystream operation
    /// without the feature, so the feature guards against accidental use only.
    #[cfg(feature = "unauthenticated-decrypt")]
    pub fn decrypt_unauthenticated(
        &self,
        level: SecurityLevel,
        nonce: &[u8; CCM_STAR_NONCE_LEN],
        payload: &mut [u8],
    ) -> Result<(), CcmError> {
        check_lengths(nonce.len(), payload.len() as u64)?;
        if level != SecurityLevel::Enc && !flawed!(unauthenticated_takes_any_level) {
            return Err(CcmError::LevelHasMic);
        }
        self.counter_mode(nonce, payload);
        Ok(())
    }
}

/// The payload of a MIC-only frame, as associated data.
fn clear(payload: &[u8]) -> &[u8] {
    if flawed!(mic_only_skips_payload) {
        return &[];
    }
    payload
}
