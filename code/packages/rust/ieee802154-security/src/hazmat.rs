//! Raw CCM* and nonce construction. **Hazardous: read this first.**
//!
//! These functions take whatever nonce they are given. Encrypting two
//! messages with the same key and nonce reveals the XOR of the plaintexts and
//! lets an attacker forge frames: confidentiality and authenticity are both
//! lost, and nothing here can detect it.
//!
//! To send frames use [`seal_frame`](crate::seal_frame) or
//! [`seal_zigbee`](crate::seal_zigbee), which take the counter from a lease
//! that can be spent only once. To receive them use
//! [`IncomingReplayGuard`](crate::IncomingReplayGuard). This module is for
//! conformance vectors, analysers and upper layers that manage nonce
//! uniqueness themselves.

use crate::{ccm_open, ccm_seal, security_level_bits, Aes128Key, SecurityError};
use ieee802154_core::SecurityLevel;

pub const CCM_STAR_NONCE_LEN: usize = 13;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CcmStarNonce([u8; CCM_STAR_NONCE_LEN]);

impl CcmStarNonce {
    pub fn new(bytes: [u8; CCM_STAR_NONCE_LEN]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; CCM_STAR_NONCE_LEN] {
        &self.0
    }
}

/// Which standard's rules build the 13-byte nonce.
///
/// Both concatenate *source address, frame counter, one security byte*, but
/// they disagree about byte order and about what the last byte is:
///
/// ```text
///               source (8)     counter (4)    last byte
/// 802.15.4      big-endian     big-endian     security level (0..=7)
/// Zigbee        little-endian  little-endian  whole security control field
/// ```
///
/// Using one for the other fails authentication on every frame, so the choice
/// is always spelled out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NonceLayout {
    /// IEEE 802.15.4 MAC-layer security (2006 and later, not TSCH).
    Ieee802154 { security_level: SecurityLevel },
    /// Zigbee network and application-support security. `security_control`
    /// must already carry the real security level: Zigbee sends those three
    /// bits as zero and the receiver restores them before this step.
    Zigbee { security_control: u8 },
}

pub fn build_ccm_star_nonce(
    source_address: u64,
    frame_counter: u32,
    layout: NonceLayout,
) -> CcmStarNonce {
    let (source, counter, last) = match layout {
        NonceLayout::Ieee802154 { security_level } => (
            source_address.to_be_bytes(),
            frame_counter.to_be_bytes(),
            security_level_bits(security_level),
        ),
        NonceLayout::Zigbee { security_control } => (
            source_address.to_le_bytes(),
            frame_counter.to_le_bytes(),
            security_control,
        ),
    };
    let mut nonce = [0u8; CCM_STAR_NONCE_LEN];
    nonce[..8].copy_from_slice(&source);
    nonce[8..12].copy_from_slice(&counter);
    nonce[12] = last;
    CcmStarNonce(nonce)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CcmStarOutput {
    pub payload: Vec<u8>,
    pub mic: Vec<u8>,
}

/// CCM* encryption under a caller-chosen nonce. **Never reuse a nonce with a
/// key.**
pub fn ccm_star_encrypt(
    key: &Aes128Key,
    nonce: CcmStarNonce,
    authenticated_data: &[u8],
    plaintext: &[u8],
    security_level: SecurityLevel,
) -> Result<CcmStarOutput, SecurityError> {
    ccm_seal(key, nonce, authenticated_data, plaintext, security_level)
}

/// Verify and decrypt. Levels without a MIC verify nothing and are refused.
pub fn ccm_star_decrypt(
    key: &Aes128Key,
    nonce: CcmStarNonce,
    authenticated_data: &[u8],
    encrypted_payload: &[u8],
    mic: &[u8],
    security_level: SecurityLevel,
) -> Result<Vec<u8>, SecurityError> {
    if security_level.mic_len() == 0 {
        return Err(SecurityError::UnauthenticatedSecurityLevel);
    }
    ccm_open(
        key,
        nonce,
        authenticated_data,
        encrypted_payload,
        mic,
        security_level,
    )
}
