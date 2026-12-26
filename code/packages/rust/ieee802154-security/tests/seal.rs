//! The send paths: the frame carries exactly the counter and source that made
//! its nonce, and the output matches published frames byte for byte.

use ieee802154_core::{Address, FrameType, KeyIdentifier, SecurityLevel};
use ieee802154_security::testing::InMemoryFrameCounterStore;
use ieee802154_security::{
    seal_frame, seal_zigbee, Aes128Key, IncomingReplayGuard, OutgoingFrameCounterLease,
    OutgoingFrameCounters, OutgoingHeader, SealError, SecurityError,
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

/// Refuse with `error` and hand the untouched counter back.
fn assert_refused(
    result: Result<Vec<u8>, SealError>,
    error: SecurityError,
) -> OutgoingFrameCounterLease {
    let refused = result.unwrap_err();
    assert_eq!(refused.error, error);
    assert_eq!(refused.to_string(), error.to_string());
    refused.unspent.expect("the counter was spent")
}

#[test]
fn unsendable_frames_are_refused_without_spending_the_counter() {
    let k = key(ANNEX_KEY);
    let ack = OutgoingHeader {
        frame_type: FrameType::Acknowledgment,
        ..command_header()
    };
    let beacon = OutgoingHeader {
        frame_type: FrameType::Beacon,
        ..command_header()
    };
    // Each of these once sealed a frame no receiver could parse.
    let pan_without_destination = OutgoingHeader {
        destination: None,
        pan_id_compression: true,
        ..command_header()
    };
    let destination_without_pan = OutgoingHeader {
        destination_pan_id: None,
        ..command_header()
    };

    let mut lease = lease(ANNEX_SOURCE, 5);
    for (header, level, error) in [
        (
            command_header(),
            SecurityLevel::None,
            SecurityError::UnauthenticatedSecurityLevel,
        ),
        (
            command_header(),
            SecurityLevel::Enc,
            SecurityError::UnauthenticatedSecurityLevel,
        ),
        (
            ack,
            SecurityLevel::EncMic32,
            SecurityError::UnsupportedOpenPayload,
        ),
        (
            beacon,
            SecurityLevel::EncMic32,
            SecurityError::UnsupportedOpenPayload,
        ),
        (
            pan_without_destination,
            SecurityLevel::Mic32,
            SecurityError::IncompleteDestination,
        ),
        (
            destination_without_pan,
            SecurityLevel::Mic32,
            SecurityError::IncompleteDestination,
        ),
    ] {
        lease = assert_refused(seal_frame(lease, &header, level, b"x", &k), error);
    }
    let no_source_pan = OutgoingHeader {
        source_pan_id: None,
        ..command_header()
    };
    let refused = seal_frame(lease, &no_source_pan, SecurityLevel::Mic32, b"x", &k).unwrap_err();
    assert!(matches!(refused.error, SecurityError::MalformedFrame(_)));

    // The counter survived every refusal: it still seals the Annex C frame.
    let command = seal_frame(
        refused.unspent.unwrap(),
        &command_header(),
        SecurityLevel::EncMic64,
        &hex("01ce"),
        &k,
    )
    .unwrap();
    assert_eq!(
        command,
        hex("2bdc842143020000000048deacffff010000000048deac060500000001d84fde529061f9c6f1")
    );
}

/// Whatever header `seal_frame` accepts, a receiver can open.
#[test]
fn every_sealed_frame_opens() {
    let k = key(ANNEX_KEY);
    let addresses = [None, Some(Address::Short(2)), Some(Address::Extended(3))];
    let mut sealed = 0;
    for frame_type in [FrameType::Data, FrameType::MacCommand, FrameType::Beacon] {
        for flags in 0..8u8 {
            for destination in addresses {
                for (destination_pan_id, source_pan_id) in [
                    (None, None),
                    (Some(1), None),
                    (None, Some(2)),
                    (Some(1), Some(2)),
                ] {
                    let header = OutgoingHeader {
                        frame_type,
                        frame_pending: flags & 1 != 0,
                        ack_request: flags & 2 != 0,
                        pan_id_compression: flags & 4 != 0,
                        destination,
                        destination_pan_id,
                        source_pan_id,
                        ..command_header()
                    };
                    let level = SecurityLevel::Mic32;
                    if let Ok(bytes) =
                        seal_frame(lease(ANNEX_SOURCE, 0), &header, level, b"\x01p", &k)
                    {
                        let opened = IncomingReplayGuard::new().open_frame(&bytes, &k, level);
                        assert_eq!(opened.unwrap(), b"\x01p", "{header:?}");
                        sealed += 1;
                    }
                }
            }
        }
    }
    // Per frame type: 8 with no destination, and for each of the two address
    // kinds 8 with a source PAN id and 4 where compression supplies it.
    assert_eq!(sealed, 3 * (8 + 2 * (8 + 4)));
}

#[test]
fn unsendable_zigbee_frames_are_refused_without_spending_the_counter() {
    let k = key(ANNEX_KEY);
    // Level 4, no extended nonce, a reserved bit, a network key without its
    // sequence number, and a sequence number for another key.
    let mut lease_left = lease(1, 0);
    for (control, sequence, error) in [
        (0x2c, Some(0), SecurityError::UnauthenticatedSecurityLevel),
        (0x0d, Some(0), SecurityError::InvalidSecurityControl),
        (0x6d, Some(0), SecurityError::InvalidSecurityControl),
        (0x2d, None, SecurityError::InvalidSecurityControl),
        (0x25, Some(0), SecurityError::InvalidSecurityControl),
    ] {
        lease_left = assert_refused(
            seal_zigbee(lease_left, control, b"", sequence, b"x", &k),
            error,
        );
    }
    // Every authenticated level can be sent.
    for level in [1, 2, 3, 5, 6, 7] {
        assert!(seal_zigbee(lease(1, 0), 0x20 | level, b"", None, b"x", &k).is_ok());
    }
}

/// The largest message and authenticated data CCM* takes with L = 2.
const LONGEST_MESSAGE: usize = 0xffff;
const LONGEST_AUTHENTICATED: usize = 0xfeff;

/// Too long is refusable, so it must not cost a counter. Each limit is tried
/// at the last length that fits and the first that does not.
#[test]
fn oversized_input_is_refused_without_spending_the_counter() {
    let k = key(ANNEX_KEY);
    // Zigbee: control, counter and source add 13 authenticated bytes.
    let header = vec![0; LONGEST_AUTHENTICATED - 13 + 1];
    let mut kept = lease(1, 0);
    kept = assert_refused(
        seal_zigbee(kept, 0x25, &header, None, b"", &k),
        SecurityError::AuthenticatedDataTooLong {
            len: LONGEST_AUTHENTICATED + 1,
        },
    );
    kept = assert_refused(
        seal_zigbee(kept, 0x25, b"", None, &vec![0; LONGEST_MESSAGE + 1], &k),
        SecurityError::MessageTooLong {
            len: LONGEST_MESSAGE + 1,
        },
    );
    assert!(seal_zigbee(kept, 0x25, &header[1..], None, b"", &k).is_ok());
    assert!(seal_zigbee(lease(1, 0), 0x25, b"", None, &vec![0; LONGEST_MESSAGE], &k).is_ok());

    // 802.15.4: the same two limits. Without encryption the payload is
    // authenticated data, after the frame header.
    let header_len = seal_frame(
        lease(ANNEX_SOURCE, 0),
        &command_header(),
        SecurityLevel::Mic32,
        b"",
        &k,
    )
    .unwrap()
    .len()
        - 4;
    let fits = vec![1; LONGEST_AUTHENTICATED - header_len];
    let kept = assert_refused(
        seal_frame(
            lease(ANNEX_SOURCE, 0),
            &command_header(),
            SecurityLevel::Mic32,
            &vec![1; fits.len() + 1],
            &k,
        ),
        SecurityError::AuthenticatedDataTooLong {
            len: LONGEST_AUTHENTICATED + 1,
        },
    );
    // Encrypted, the command identifier stays open and the rest is message.
    let kept = assert_refused(
        seal_frame(
            kept,
            &command_header(),
            SecurityLevel::EncMic32,
            &vec![1; LONGEST_MESSAGE + 2],
            &k,
        ),
        SecurityError::MessageTooLong {
            len: LONGEST_MESSAGE + 1,
        },
    );
    assert!(seal_frame(kept, &command_header(), SecurityLevel::Mic32, &fits, &k).is_ok());
}
