//! The send paths: the frame carries exactly the counter and source that made
//! its nonce, and the output matches published frames byte for byte.

use ieee802154_core::{Address, FrameType, KeyIdentifier, SecurityLevel};
use ieee802154_security::{
    seal_frame, seal_zigbee, Aes128Key, InMemoryFrameCounterStore, IncomingReplayGuard,
    OutgoingFrameCounterLease, OutgoingFrameCounters, OutgoingHeader, SecurityError,
};
use std::num::NonZeroU32;

fn hex(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn key(text: &str) -> Aes128Key {
    Aes128Key::new(hex(text).try_into().unwrap())
}

const ANNEX_KEY: &str = "c0c1c2c3c4c5c6c7c8c9cacbcccdcecf";
const ANNEX_SOURCE: u64 = 0xacde_4800_0000_0001;

fn lease(source: u64, counter: u32) -> OutgoingFrameCounterLease {
    let mut counters =
        OutgoingFrameCounters::new(InMemoryFrameCounterStore::new(), NonZeroU32::MIN);
    counters.provision(source, counter).unwrap();
    counters.reserve_next(source).unwrap()
}

fn command_header() -> OutgoingHeader {
    OutgoingHeader {
        frame_type: FrameType::MacCommand,
        frame_pending: false,
        ack_request: true,
        pan_id_compression: false,
        sequence_number: 0x84,
        destination_pan_id: Some(0x4321),
        destination: Some(Address::Extended(0xacde_4800_0000_0002)),
        source_pan_id: Some(0xffff),
        key_identifier: KeyIdentifier::Implicit,
    }
}

/// IEEE 802.15.4 Annex C, secured MAC command and beacon frames (sources as in
/// `vectors.rs`).
#[test]
fn sealed_frames_match_annex_c() {
    let command = seal_frame(
        lease(ANNEX_SOURCE, 5),
        &command_header(),
        SecurityLevel::EncMic64,
        &hex("01ce"),
        &key(ANNEX_KEY),
    )
    .unwrap();
    assert_eq!(
        command,
        hex("2bdc842143020000000048deacffff010000000048deac060500000001d84fde529061f9c6f1")
    );

    let beacon_header = OutgoingHeader {
        frame_type: FrameType::Beacon,
        ack_request: false,
        destination_pan_id: None,
        destination: None,
        source_pan_id: Some(0x4321),
        ..command_header()
    };
    let beacon = seal_frame(
        lease(ANNEX_SOURCE, 5),
        &beacon_header,
        SecurityLevel::Mic64,
        &hex("55cf000051525354"),
        &key(ANNEX_KEY),
    )
    .unwrap();
    assert_eq!(
        beacon,
        hex("08d0842143010000000048deac020500000055cf000051525354223bc1ec841ab553")
    );
}

/// The worked Zigbee network-layer frame of `vectors.rs`, from the sender side.
#[test]
fn a_sealed_zigbee_frame_matches_the_worked_example() {
    let sealed = seal_zigbee(
        lease(0x0015_8d00_01e8_3c01, 0xe1),
        0x2d,
        &hex("480200008a5c1e5d"),
        Some(1),
        &hex("00011200040101 6218c30a5500210100"),
        &key("ad8ebbc4f96ae7000506d3fcd1627fb8"),
    )
    .unwrap();
    assert_eq!(
        sealed,
        hex("480200008a5c1e5d 28 e1000000 013ce801008d1500 01
             ea59de1f960eea8aee185a1189309641 4e05a243")
    );
}

#[test]
fn what_one_side_seals_the_other_opens_once() {
    let mut counters =
        OutgoingFrameCounters::new(InMemoryFrameCounterStore::new(), NonZeroU32::MIN);
    counters.provision(ANNEX_SOURCE, 0).unwrap();
    let mut guard = IncomingReplayGuard::new();
    for round in 0..3u8 {
        let bytes = seal_frame(
            counters.reserve_next(ANNEX_SOURCE).unwrap(),
            &command_header(),
            SecurityLevel::EncMic32,
            &[0x01, round],
            &key(ANNEX_KEY),
        )
        .unwrap();
        let open = |guard: &mut IncomingReplayGuard| {
            guard.open_frame(&bytes, &key(ANNEX_KEY), SecurityLevel::EncMic32)
        };
        assert_eq!(open(&mut guard).unwrap(), [0x01, round]);
        assert_eq!(open(&mut guard), Err(SecurityError::ReplayedFrame));
    }
}

#[test]
fn unsendable_frames_are_refused() {
    let k = key(ANNEX_KEY);
    for level in [SecurityLevel::None, SecurityLevel::Enc] {
        assert_eq!(
            seal_frame(lease(1, 0), &command_header(), level, b"x", &k),
            Err(SecurityError::UnauthenticatedSecurityLevel)
        );
    }
    let ack = OutgoingHeader {
        frame_type: FrameType::Acknowledgment,
        ..command_header()
    };
    let beacon = OutgoingHeader {
        frame_type: FrameType::Beacon,
        ..command_header()
    };
    for header in [ack, beacon] {
        assert_eq!(
            seal_frame(lease(1, 0), &header, SecurityLevel::EncMic32, b"x", &k),
            Err(SecurityError::UnsupportedOpenPayload)
        );
    }
    let no_pan = OutgoingHeader {
        source_pan_id: None,
        ..command_header()
    };
    assert!(matches!(
        seal_frame(lease(1, 0), &no_pan, SecurityLevel::Mic32, b"x", &k),
        Err(SecurityError::MalformedFrame(_))
    ));

    // Level 4, no extended nonce, a reserved bit, a network key without its
    // sequence number, and a sequence number for another key.
    for (control, sequence, error) in [
        (0x2c, Some(0), SecurityError::UnauthenticatedSecurityLevel),
        (0x0d, Some(0), SecurityError::InvalidSecurityControl),
        (0x6d, Some(0), SecurityError::InvalidSecurityControl),
        (0x2d, None, SecurityError::InvalidSecurityControl),
        (0x25, Some(0), SecurityError::InvalidSecurityControl),
    ] {
        assert_eq!(
            seal_zigbee(lease(1, 0), control, b"", sequence, b"x", &k),
            Err(error),
            "{control:#x}"
        );
    }
    // Every authenticated level can be sent.
    for level in [1, 2, 3, 5, 6, 7] {
        assert!(seal_zigbee(lease(1, 0), 0x20 | level, b"", None, b"x", &k).is_ok());
    }
}
