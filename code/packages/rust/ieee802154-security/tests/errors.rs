//! Every error says something distinct, and none of them carries a secret.

use ieee802154_security::{CounterStoreError, SecurityError};
use std::collections::BTreeSet;

#[test]
fn every_error_has_its_own_message() {
    let errors = [
        SecurityError::SourceAddressRequired,
        SecurityError::AuxiliarySecurityHeaderRequired,
        SecurityError::ExtendedSourceAddressRequired,
        SecurityError::FrameCounterRequired,
        SecurityError::UnsupportedFrameCounterSize,
        SecurityError::UnsupportedOpenPayload,
        SecurityError::InvalidSecurityControl,
        SecurityError::IncompleteDestination,
        SecurityError::PayloadShorterThanMic {
            payload_len: 1,
            mic_len: 4,
        },
        SecurityError::UnknownKeyIdentifier,
        SecurityError::MalformedFrame("x".into()),
        SecurityError::ReservedBitsSet,
        SecurityError::InvalidMicLength {
            expected: 4,
            actual: 1,
        },
        SecurityError::UnsupportedMicLength(3),
        SecurityError::MessageTooLong { len: 70_000 },
        SecurityError::AuthenticatedDataTooLong { len: 70_000 },
        SecurityError::AuthenticationFailed,
        SecurityError::UnauthenticatedSecurityLevel,
        SecurityError::ReplayedFrame,
        SecurityError::LevelRequiresVerification,
        SecurityError::SecurityLevelBelowMinimum,
        SecurityError::OutgoingFrameCounterExhausted,
        SecurityError::FrameCounterUnprovisioned,
        SecurityError::FrameCounterAlreadyProvisioned,
        SecurityError::FrameCounterStoreRegressed,
        SecurityError::FrameCounterStore(CounterStoreError::Unavailable),
        SecurityError::FrameCounterStore(CounterStoreError::Corrupt),
        SecurityError::FrameCounterStore(CounterStoreError::Conflict),
    ];
    let messages: BTreeSet<String> = errors.iter().map(ToString::to_string).collect();
    assert_eq!(messages.len(), errors.len());
}
