//! Known-answer tests for both CCM* nonce layouts.
//!
//! Only hex vectors are reproduced here.
//!
//! IEEE 802.15.4: the secured beacon, data and MAC command frames of
//! IEEE 802.15.4 Annex C (C.2 in both the 2006 and 2015 numbering), as carried
//! by two open test suites:
//! * Tock, `capsules_extra/test/aes_ccm.rs`
//! * OpenThread, `tests/unit/test_aes.cpp` (beacon and command frames)
//!
//! Zigbee: a secured network-layer frame worked through at
//! <https://lucidar.me/en/zigbee/zigbee-frame-encryption-with-aes-128-ccm/>.
//! The field order matches `zbee_sec_make_nonce` in Wireshark's
//! `epan/dissectors/packet-zbee-security.c`.

use ieee802154_core::SecurityLevel;
use ieee802154_security::hazmat::{
    build_ccm_star_nonce, ccm_star_decrypt, ccm_star_encrypt, NonceLayout,
};
use ieee802154_security::{Aes128Key, SecuredFrameParts, SecurityError};

fn hex(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    assert_eq!(digits.len() % 2, 0);
    digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn annex_key() -> Aes128Key {
    Aes128Key::new(hex("c0c1c2c3c4c5c6c7 c8c9cacbcccdcecf").try_into().unwrap())
}

/// Extended source address and frame counter shared by the Annex C frames.
const ANNEX_SOURCE: u64 = 0xacde_4800_0000_0001;
const ANNEX_COUNTER: u32 = 5;

struct AnnexFrame {
    secured: &'static str,
    nonce: &'static str,
    level: SecurityLevel,
    /// The full MAC payload once unsecured.
    payload: &'static str,
}

const ANNEX_FRAMES: [AnnexFrame; 3] = [
    // Beacon: authenticated only (MIC-64), so the payload is all visible.
    AnnexFrame {
        secured: "08d0842143010000000048deac020500000055cf000051525354223bc1ec841ab553",
        nonce: "acde480000000001 00000005 02",
        level: SecurityLevel::Mic64,
        payload: "55cf000051525354",
    },
    // Data: encrypted only.
    AnnexFrame {
        secured: "69dc842143020000000048deac010000000048deac0405000000d43e022b",
        nonce: "acde480000000001 00000005 04",
        level: SecurityLevel::Enc,
        payload: "61626364",
    },
    // MAC command: the command identifier (01) stays in the clear.
    AnnexFrame {
        secured: "2bdc842143020000000048deacffff010000000048deac060500000001d84fde529061f9c6f1",
        nonce: "acde480000000001 00000005 06",
        level: SecurityLevel::EncMic64,
        payload: "01ce",
    },
];

#[test]
fn ieee802154_nonce_matches_annex_c() {
    for vector in &ANNEX_FRAMES {
        let nonce = build_ccm_star_nonce(
            ANNEX_SOURCE,
            ANNEX_COUNTER,
            NonceLayout::Ieee802154 {
                security_level: vector.level,
            },
        );
        assert_eq!(nonce.as_bytes().to_vec(), hex(vector.nonce));
    }
}

/// The beacon and command frames carry a MIC and are verified.
#[test]
fn annex_c_authenticated_frames_verify() {
    for vector in [&ANNEX_FRAMES[0], &ANNEX_FRAMES[2]] {
        let parts = SecuredFrameParts::parse(&hex(vector.secured)).unwrap();
        assert_eq!(parts.nonce.as_bytes().to_vec(), hex(vector.nonce));
        assert_eq!(
            parts.decrypt_and_verify(&annex_key()).unwrap(),
            hex(vector.payload)
        );
    }
}

/// The data frame is encryption only: it can be decrypted, not verified.
#[test]
fn annex_c_data_frame_decrypts_only_without_authentication() {
    let vector = &ANNEX_FRAMES[1];
    let parts = SecuredFrameParts::parse(&hex(vector.secured)).unwrap();
    assert_eq!(parts.nonce.as_bytes().to_vec(), hex(vector.nonce));
    assert_eq!(
        parts.decrypt_and_verify(&annex_key()),
        Err(SecurityError::UnauthenticatedSecurityLevel)
    );
    assert_eq!(
        parts.decrypt_unauthenticated(&annex_key()).unwrap(),
        hex(vector.payload)
    );
}

#[test]
fn annex_c_frames_secure() {
    for vector in &ANNEX_FRAMES {
        let secured = hex(vector.secured);
        let parts = SecuredFrameParts::parse(&secured).unwrap();
        // What an authentication-only sender hands over is the whole payload;
        // otherwise only the private part.
        let message = if parts.has_encrypted_payload() {
            hex(vector.payload)[parts.open_payload.len()..].to_vec()
        } else {
            hex(vector.payload)
        };
        let header_len = parts.authenticated_data.len()
            - if parts.has_encrypted_payload() {
                0
            } else {
                parts.open_payload.len()
            };

        let output = ccm_star_encrypt(
            &annex_key(),
            parts.nonce,
            &parts.authenticated_data[..header_len],
            &message,
            vector.level,
        )
        .unwrap();

        let mut tail = output.payload;
        tail.extend(output.mic);
        assert!(secured.ends_with(&tail), "{tail:02x?}");
    }
}

#[test]
fn zigbee_network_frame_decrypts_with_the_zigbee_layout() {
    let key = Aes128Key::new(hex("ad8ebbc4f96ae700 0506d3fcd1627fb8").try_into().unwrap());
    // 0x2d: level 5, network key, extended nonce. The level bits travel as
    // zero on the air; the receiver puts the network's level back first.
    let nonce = build_ccm_star_nonce(
        0x0015_8d00_01e8_3c01,
        0xe1,
        NonceLayout::Zigbee {
            security_control: 0x2d,
        },
    );
    assert_eq!(
        nonce.as_bytes().to_vec(),
        hex("013ce801008d1500 e1000000 2d")
    );
    let authenticated = hex("480200008a5c1e5d 2de1000000013ce801008d150001");
    let ciphertext = hex("ea59de1f960eea8aee185a1189309641");
    // The encrypted tag U as sent on air (the unencrypted tag is ac4c76af).
    let mic = hex("4e05a243");

    let plaintext = ccm_star_decrypt(
        &key,
        nonce,
        &authenticated,
        &ciphertext,
        &mic,
        SecurityLevel::EncMic32,
    )
    .unwrap();
    assert_eq!(plaintext, hex("00011200040101 6218c30a5500210100"));

    // The other layout must not open it.
    let wrong = build_ccm_star_nonce(
        0x0015_8d00_01e8_3c01,
        0xe1,
        NonceLayout::Ieee802154 {
            security_level: SecurityLevel::EncMic32,
        },
    );
    assert_eq!(
        ccm_star_decrypt(
            &key,
            wrong,
            &authenticated,
            &ciphertext,
            &mic,
            SecurityLevel::EncMic32
        ),
        Err(SecurityError::AuthenticationFailed)
    );
}

/// Where the clear part of a payload ends is only implemented for data frames
/// and pre-2015 MAC commands. Anything else is refused, not guessed.
#[test]
fn encrypted_frames_with_an_unknown_open_payload_are_refused() {
    // The Annex C command frame, relabelled as a beacon (type 0) ...
    let mut beacon = hex(ANNEX_FRAMES[2].secured);
    beacon[0] &= !0x07;
    // ... and as a 2015 command (version bits 13-12 = 2).
    let mut command_2015 = hex(ANNEX_FRAMES[2].secured);
    command_2015[1] = (command_2015[1] & !0x30) | 0x20;

    for bytes in [beacon, command_2015] {
        assert_eq!(
            SecuredFrameParts::parse(&bytes),
            Err(SecurityError::UnsupportedOpenPayload)
        );
    }
}

/// L = 2 caps a message, and the CTR block counter, at 16 bits.
#[test]
fn oversized_messages_are_refused_in_both_directions() {
    let nonce = build_ccm_star_nonce(
        ANNEX_SOURCE,
        ANNEX_COUNTER,
        NonceLayout::Ieee802154 {
            security_level: SecurityLevel::EncMic32,
        },
    );
    let long = vec![0; 65_536];
    let expected = SecurityError::MessageTooLong { len: long.len() };
    assert_eq!(
        ccm_star_encrypt(&annex_key(), nonce, &[], &long, SecurityLevel::EncMic32),
        Err(expected.clone())
    );
    assert_eq!(
        ccm_star_decrypt(
            &annex_key(),
            nonce,
            &[],
            &long,
            &[0; 4],
            SecurityLevel::EncMic32
        ),
        Err(expected)
    );
}

/// Every header bit is covered: a flipped bit is refused, never ignored.
#[test]
fn a_flipped_header_bit_never_authenticates() {
    for vector in [&ANNEX_FRAMES[0], &ANNEX_FRAMES[2]] {
        let secured = hex(vector.secured);
        let parts = SecuredFrameParts::parse(&secured).unwrap();
        let header_len = parts.authenticated_data.len() - parts.open_payload.len();
        // What is authenticated is what arrived.
        assert_eq!(
            parts.authenticated_data[..],
            secured[..parts.authenticated_data.len()]
        );
        for bit in 0..header_len * 8 {
            let mut flipped = secured.clone();
            flipped[bit / 8] ^= 1 << (bit % 8);
            let outcome = SecuredFrameParts::parse(&flipped)
                .and_then(|parts| parts.decrypt_and_verify(&annex_key()));
            assert!(outcome.is_err(), "bit {bit}");
        }
    }
}

#[test]
fn reserved_bits_are_refused_by_name() {
    let beacon = hex(ANNEX_FRAMES[0].secured);
    // Frame control bits 7, 8 and 9; security control (byte 13) bit 7.
    for (byte, mask) in [(0, 0x80), (1, 0x02), (13, 0x80)] {
        let mut flipped = beacon.clone();
        flipped[byte] ^= mask;
        assert_eq!(
            SecuredFrameParts::parse(&flipped),
            Err(SecurityError::ReservedBitsSet),
            "byte {byte} mask {mask:#x}"
        );
    }
}

#[test]
fn raw_decryption_refuses_levels_that_verify_nothing() {
    let nonce = build_ccm_star_nonce(
        ANNEX_SOURCE,
        ANNEX_COUNTER,
        NonceLayout::Ieee802154 {
            security_level: SecurityLevel::Enc,
        },
    );
    for level in [SecurityLevel::None, SecurityLevel::Enc] {
        assert_eq!(
            ccm_star_decrypt(&annex_key(), nonce, b"", b"forged", b"", level),
            Err(SecurityError::UnauthenticatedSecurityLevel)
        );
    }
}

#[test]
fn raw_decryption_refuses_a_mic_of_the_wrong_length() {
    let nonce = build_ccm_star_nonce(
        ANNEX_SOURCE,
        ANNEX_COUNTER,
        NonceLayout::Ieee802154 {
            security_level: SecurityLevel::Mic64,
        },
    );
    assert_eq!(
        ccm_star_decrypt(
            &annex_key(),
            nonce,
            b"header",
            b"",
            &[0; 4],
            SecurityLevel::Mic64
        ),
        Err(SecurityError::InvalidMicLength {
            expected: 8,
            actual: 4
        })
    );
}

/// Information elements and a command without its identifier both leave the
/// clear part of the payload unknown.
#[test]
fn encrypted_frames_whose_clear_part_cannot_be_found_are_refused() {
    // The command frame, relabelled as 2015 data with information elements.
    let mut elements = hex(ANNEX_FRAMES[2].secured);
    elements[0] = (elements[0] & !0x07) | 0x01;
    elements[1] = (elements[1] & !0x30) | 0x22;
    // The command frame with the two payload bytes cut out: header and MIC.
    let mut empty = hex(ANNEX_FRAMES[2].secured);
    let mic_at = empty.len() - 8;
    empty.drain(mic_at - 2..mic_at);

    for bytes in [elements, empty] {
        assert_eq!(
            SecuredFrameParts::parse(&bytes),
            Err(SecurityError::UnsupportedOpenPayload)
        );
    }
}
