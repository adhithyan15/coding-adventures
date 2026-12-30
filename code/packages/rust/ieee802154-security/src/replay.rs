//! Replay protection that cannot be driven in the wrong order.
//!
//! A frame counter is only worth something once the frame carrying it has been
//! authenticated. If the window moved first, one forged frame with a huge
//! counter would make every genuine frame after it look like a replay. So there
//! is a single operation, and the window itself is private:
//!
//! ```text
//! open_frame:  strong enough? ──► authentic? ──► newer? ──► advance, release
//!                    │ no              │ no          │ no
//!                    ▼                 ▼             ▼
//!              window untouched (all three)
//! ```
//!
//! The windows live in memory. After a reset they are empty, so frames captured
//! earlier are accepted once more unless the caller saves
//! [`IncomingReplayGuard::highest_seen`] and calls
//! [`IncomingReplayGuard::restore`].

use crate::{
    Aes128Key, NormalizedKeyIdentifier, SecuredFrameParts, SecurityError,
    MAX_OUTGOING_FRAME_COUNTER,
};
use coding_adventures_zeroize::Zeroizing;
use ieee802154_core::SecurityLevel;
use std::collections::BTreeMap;

/// The highest authenticated frame counter per (source, key identifier).
///
/// The key identifier is part of the authenticated header, so an attacker
/// cannot move a frame to another window.
#[derive(Debug, Default)]
pub struct IncomingReplayGuard {
    highest: BTreeMap<(u64, NormalizedKeyIdentifier), u32>,
}

impl IncomingReplayGuard {
    pub fn new() -> Self {
        Self::default()
    }

    /// Authenticate the frame in `received` (without FCS) under `key`, require its counter to be newer than
    /// everything accepted before, and only then record it and return the MAC
    /// payload.
    ///
    /// `minimum_level` is the receiver's policy and has no default. A level
    /// meets it only if it encrypts whenever the minimum does *and* its MIC is
    /// at least as long, so `Mic128` does not satisfy `EncMic32`. Security
    /// levels without a MIC are refused whatever the policy: nothing about
    /// such a frame, its counter included, is authentic. An unsecured frame
    /// has no level and is refused too.
    pub fn open_frame(
        &mut self,
        received: &[u8],
        key: &Aes128Key,
        minimum_level: SecurityLevel,
    ) -> Result<Vec<u8>, SecurityError> {
        let parts = SecuredFrameParts::parse(received)?;
        let level = parts.context.security_level();
        if level.mic_len() == 0 {
            return Err(SecurityError::UnauthenticatedSecurityLevel);
        }
        if level.mic_len() < minimum_level.mic_len()
            || (minimum_level.encrypts() && !level.encrypts())
        {
            return Err(SecurityError::SecurityLevelBelowMinimum);
        }
        // Wiped if the frame turns out to be a replay.
        let mut payload = Zeroizing::new(parts.decrypt_and_verify(key)?);

        let counter = parts.context.frame_counter();
        let window = (
            parts.context.source_address(),
            parts.context.key_identifier().clone(),
        );
        let replayed = self
            .highest
            .get(&window)
            .is_some_and(|&highest| counter <= highest);
        if replayed || counter > MAX_OUTGOING_FRAME_COUNTER {
            return Err(SecurityError::ReplayedFrame);
        }
        self.highest.insert(window, counter);
        Ok(std::mem::take(&mut *payload))
    }

    pub fn highest_seen(
        &self,
        source_address: u64,
        key_identifier: &NormalizedKeyIdentifier,
    ) -> Option<u32> {
        self.highest
            .get(&(source_address, key_identifier.clone()))
            .copied()
    }

    /// Load a saved window. It can only move forward.
    pub fn restore(
        &mut self,
        source_address: u64,
        key_identifier: NormalizedKeyIdentifier,
        highest: u32,
    ) {
        let entry = self
            .highest
            .entry((source_address, key_identifier))
            .or_insert(highest);
        *entry = (*entry).max(highest);
    }

    /// Drop a window when its key is replaced by a new one. Doing this while
    /// the old key is still accepted re-admits old frames.
    pub fn forget(&mut self, source_address: u64, key_identifier: &NormalizedKeyIdentifier) {
        self.highest
            .remove(&(source_address, key_identifier.clone()));
    }
}
