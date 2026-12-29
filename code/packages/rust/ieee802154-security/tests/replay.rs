//! Authentication, freshness and window movement are one step.

use ieee802154_core::{
    Address, AddressMode, AuxiliarySecurityHeader, FrameControl, FrameCounter, FrameType,
    FrameVersion, KeyIdentifier, KeyIdentifierMode, MacFrame, SecurityControl, SecurityLevel,
};
use ieee802154_security::hazmat::ccm_star_encrypt;
use ieee802154_security::{
    Aes128Key, IncomingReplayGuard, NormalizedKeyIdentifier, SecuredFrameParts, SecurityError,
};

const SOURCE: u64 = 0x8877_6655_4433_2211;
const KEY_ID: NormalizedKeyIdentifier = NormalizedKeyIdentifier::KeyIndex(2);

fn key() -> Aes128Key {
    Aes128Key::new([0x5c; 16])
}

/// A correctly secured data frame.
fn secured(counter: u32, level: SecurityLevel, payload: &[u8]) -> Vec<u8> {
    let mut frame = MacFrame {
        frame_control: FrameControl {
            frame_type: FrameType::Data,
            security_enabled: true,
            frame_pending: false,
            ack_request: false,
            pan_id_compression: true,
            sequence_number_suppression: false,
            information_elements_present: false,
            destination_address_mode: AddressMode::Short,
            frame_version: FrameVersion::Ieee8021542006,
            source_address_mode: AddressMode::Extended,
        },
        sequence_number: Some(1),
        destination_pan_id: Some(0x1234),
        destination: Some(Address::Short(0x5678)),
        source_pan_id: Some(0x1234),
        source: Some(Address::Extended(SOURCE)),
        auxiliary_security_header: Some(AuxiliarySecurityHeader {
            security_control: SecurityControl {
                security_level: level,
                key_identifier_mode: KeyIdentifierMode::KeyIndex,
                frame_counter_suppression: false,
                frame_counter_size_5: false,
            },
            frame_counter: Some(FrameCounter::Counter32(counter)),
            key_identifier: KeyIdentifier::KeyIndex(2),
        }),
        // A placeholder of the right length, to learn the header and nonce.
        payload: vec![0; level.mic_len()],
        fcs: None,
    };
    let parts = SecuredFrameParts::parse(&frame.encode().unwrap()).unwrap();
    let header_len = parts.authenticated_data.len() - parts.open_payload.len();
    let output = ccm_star_encrypt(
        &key(),
        parts.nonce,
        &parts.authenticated_data[..header_len],
        payload,
        level,
    )
    .unwrap();
    frame.payload = [output.payload, output.mic].concat();
    frame.encode().unwrap()
}

fn forged(mut frame: Vec<u8>) -> Vec<u8> {
    *frame.last_mut().unwrap() ^= 1;
    frame
}

#[test]
fn a_genuine_frame_opens_once() {
    let mut guard = IncomingReplayGuard::new();
    for level in [SecurityLevel::EncMic32, SecurityLevel::Mic64] {
        let counter = level.mic_len() as u32;
        let frame = secured(counter, level, b"reading");
        assert_eq!(
            guard
                .open_frame(&frame, &key(), SecurityLevel::Mic32)
                .unwrap(),
            b"reading"
        );
        assert_eq!(
            guard.open_frame(&frame, &key(), SecurityLevel::Mic32),
            Err(SecurityError::ReplayedFrame)
        );
    }
    assert_eq!(
        guard.open_frame(
            &secured(3, SecurityLevel::EncMic32, b"old"),
            &key(),
            SecurityLevel::Mic32
        ),
        Err(SecurityError::ReplayedFrame)
    );
    assert_eq!(guard.highest_seen(SOURCE, &KEY_ID), Some(8));
}

/// The test a "advance first, authenticate second" mutant fails.
#[test]
fn a_forged_frame_does_not_move_the_window() {
    let mut guard = IncomingReplayGuard::new();
    guard
        .open_frame(
            &secured(10, SecurityLevel::EncMic32, b"a"),
            &key(),
            SecurityLevel::Mic32,
        )
        .unwrap();

    let attack = forged(secured(1_000_000, SecurityLevel::EncMic32, b"b"));
    assert_eq!(
        guard.open_frame(&attack, &key(), SecurityLevel::Mic32),
        Err(SecurityError::AuthenticationFailed)
    );
    assert_eq!(guard.highest_seen(SOURCE, &KEY_ID), Some(10));

    // Recovery: the next genuine frame is accepted.
    assert_eq!(
        guard
            .open_frame(
                &secured(11, SecurityLevel::EncMic32, b"c"),
                &key(),
                SecurityLevel::Mic32
            )
            .unwrap(),
        b"c"
    );
}

#[test]
fn levels_without_a_mic_are_refused() {
    let mut guard = IncomingReplayGuard::new();
    for level in [SecurityLevel::None, SecurityLevel::Enc] {
        assert_eq!(
            guard.open_frame(&secured(50, level, b"x"), &key(), SecurityLevel::Mic32),
            Err(SecurityError::UnauthenticatedSecurityLevel)
        );
    }
    assert_eq!(guard.highest_seen(SOURCE, &KEY_ID), None);
}

#[test]
fn the_reserved_counter_is_refused() {
    let mut guard = IncomingReplayGuard::new();
    assert_eq!(
        guard.open_frame(
            &secured(u32::MAX, SecurityLevel::Mic32, b"x"),
            &key(),
            SecurityLevel::Mic32
        ),
        Err(SecurityError::ReplayedFrame)
    );
    assert_eq!(guard.highest_seen(SOURCE, &KEY_ID), None);
}

#[test]
fn a_saved_window_survives_a_reset_and_only_moves_forward() {
    let mut guard = IncomingReplayGuard::new();
    guard.restore(SOURCE, KEY_ID, 20);
    guard.restore(SOURCE, KEY_ID, 5);
    assert_eq!(guard.highest_seen(SOURCE, &KEY_ID), Some(20));
    assert_eq!(
        guard.open_frame(
            &secured(20, SecurityLevel::EncMic32, b"x"),
            &key(),
            SecurityLevel::Mic32
        ),
        Err(SecurityError::ReplayedFrame)
    );
    // A replaced key starts over.
    guard.forget(SOURCE, &KEY_ID);
    assert!(guard
        .open_frame(
            &secured(0, SecurityLevel::EncMic32, b"x"),
            &key(),
            SecurityLevel::Mic32
        )
        .is_ok());
}

/// Stronger means: encrypts if the minimum does, and a MIC no shorter.
#[test]
fn frames_below_the_minimum_level_are_refused() {
    use SecurityLevel::{Enc, EncMic128, EncMic32, EncMic64, Mic128, Mic32, Mic64};
    let levels = [Mic32, Mic64, Mic128, EncMic32, EncMic64, EncMic128];
    for minimum in [SecurityLevel::None, Enc].into_iter().chain(levels) {
        for level in levels {
            let mut guard = IncomingReplayGuard::new();
            let outcome = guard.open_frame(&secured(1, level, b"x"), &key(), minimum);
            let strong_enough =
                level.mic_len() >= minimum.mic_len() && (level.encrypts() || !minimum.encrypts());
            if strong_enough {
                assert!(outcome.is_ok(), "{level:?} under {minimum:?}");
            } else {
                assert_eq!(outcome, Err(SecurityError::SecurityLevelBelowMinimum));
                assert_eq!(guard.highest_seen(SOURCE, &KEY_ID), Option::None);
            }
        }
    }
}

#[test]
fn levels_without_a_mic_are_never_verified() {
    for level in [SecurityLevel::None, SecurityLevel::Enc] {
        let parts = SecuredFrameParts::parse(&secured(1, level, b"x")).unwrap();
        assert_eq!(
            parts.decrypt_and_verify(&key()),
            Err(SecurityError::UnauthenticatedSecurityLevel)
        );
        assert_eq!(parts.decrypt_unauthenticated(&key()).unwrap(), b"x");
    }
    let parts = SecuredFrameParts::parse(&secured(1, SecurityLevel::Mic32, b"x")).unwrap();
    assert_eq!(
        parts.decrypt_unauthenticated(&key()),
        Err(SecurityError::LevelRequiresVerification)
    );
}
