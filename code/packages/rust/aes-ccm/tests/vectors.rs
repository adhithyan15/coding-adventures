//! Published test vectors. None is computed by this crate.
//!
//! | Set | Exact source | Covers |
//! |---|---|---|
//! | RFC 3610 section 8, vectors 1 to 24 | the RFC text | CCM, `M` = 8 and 10, nonce 13 |
//! | NIST SP 800-38C appendix C, examples 1 to 4 | the publication | `M` = 4, 6, 8, 14; nonce 7, 8, 12, 13; 64 KiB of associated data |
//! | IEEE 802.15.4 annex C.2, beacon, data and command frames | **second hand**: Tock `capsules/extra/src/test/aes_ccm.rs` at commit dde1032870f9 (Apache-2.0 or MIT), which cites IEEE 802.15.4-2015 | CCM\* levels 2, 4 and 6 |
//!
//! The IEEE standard's own text was not consulted. OpenThread
//! `tests/unit/test_aes.cpp` at commit 690a72be3ffb gives the same bytes for the
//! beacon and command frames, citing the 2006 edition.

#[path = "data/rfc3610.rs"]
mod rfc3610;

use coding_adventures_aes_ccm::{AesCcm, CcmError, SecurityLevel};

fn hex(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_digit(16).expect("hex") as u8)
        .collect();
    digits.chunks(2).map(|p| p[0] << 4 | p[1]).collect()
}

fn array<const N: usize>(text: &str) -> [u8; N] {
    hex(text).try_into().expect("length")
}

/// Seal and compare with the published bytes; open them again; then flip
/// bits of the tag (every bit, or one per byte for the 64 KiB example).
fn case<const M: usize>(
    key: &str,
    nonce: &[u8],
    aad: &[u8],
    plain: &[u8],
    cipher: &[u8],
    tag: &[u8],
    name: &str,
) {
    let ccm = AesCcm::new(&array(key));
    let tag: [u8; M] = tag.try_into().expect("tag length");
    let mut buffer = plain.to_vec();
    assert_eq!(ccm.seal(nonce, aad, &mut buffer), Ok(tag), "{name}");
    assert_eq!(buffer, cipher, "{name}");
    let step = if aad.len() > 1_000 { 9 } else { 1 };
    for bit in (0..M * 8).step_by(step) {
        let mut bad = tag;
        bad[bit / 8] ^= 1 << (bit % 8);
        assert_eq!(
            ccm.open(nonce, aad, &mut buffer, &bad),
            Err(CcmError::TagMismatch),
            "{name} bit {bit}"
        );
        assert_eq!(buffer, cipher, "{name}: a refused open writes nothing");
    }
    assert_eq!(ccm.open(nonce, aad, &mut buffer, &tag), Ok(()), "{name}");
    assert_eq!(buffer, plain, "{name}");
}

#[test]
fn rfc_3610_packet_vectors() {
    for (number, key, nonce, header, input, output) in rfc3610::PACKETS {
        let (nonce, input, output) = (hex(nonce), hex(input), hex(output));
        assert_eq!(&output[..header], &input[..header], "header in clear");
        let plain = &input[header..];
        let (cipher, tag) = output[header..].split_at(plain.len());
        let name = format!("RFC 3610 vector {number}");
        match tag.len() {
            8 => case::<8>(key, &nonce, &input[..header], plain, cipher, tag, &name),
            10 => case::<10>(key, &nonce, &input[..header], plain, cipher, tag, &name),
            other => panic!("{name}: tag of {other}"),
        }
    }
}

/// NIST SP 800-38C appendix C.
#[test]
fn sp_800_38c_examples() {
    const KEY: &str = "40414243 44454647 48494a4b 4c4d4e4f";
    // C.1
    case::<4>(
        KEY,
        &hex("10111213 141516"),
        &hex("00010203 04050607"),
        &hex("20212223"),
        &hex("7162015b"),
        &hex("4dac255d"),
        "C.1",
    );
    // C.2
    case::<6>(
        KEY,
        &hex("10111213 14151617"),
        &hex("00010203 04050607 08090a0b 0c0d0e0f"),
        &hex("20212223 24252627 28292a2b 2c2d2e2f"),
        &hex("d2a1f0e0 51ea5f62 081a7792 073d593d"),
        &hex("1fc64fbf accd"),
        "C.2",
    );
    // C.3
    case::<8>(
        KEY,
        &hex("10111213 14151617 18191a1b"),
        &hex("00010203 04050607 08090a0b 0c0d0e0f 10111213"),
        &hex("20212223 24252627 28292a2b 2c2d2e2f 30313233 34353637"),
        &hex("e3b201a9 f5b71a7a 9b1ceaec cd97e70b 6176aad9 a4428aa5"),
        &hex("484392fb c1b09951"),
        "C.3",
    );
    // C.4: the associated data is the bytes 00 to ff repeated to 524288 bits,
    // long enough to need the six-byte length prefix.
    let aad: Vec<u8> = (0..65_536u32).map(|i| i as u8).collect();
    case::<14>(
        KEY,
        &hex("10111213 14151617 18191a1b 1c"),
        &aad,
        &hex("20212223 24252627 28292a2b 2c2d2e2f 30313233 34353637 38393a3b 3c3d3e3f"),
        &hex("69915dad 1e84c637 6a68c296 7e4dab61 5ae0fd1f aec44cc4 84828529 463ccf72"),
        &hex("b4ac6bec 93e8598e 7f0dadbc ea5b"),
        "C.4",
    );
}

// IEEE 802.15.4 annex C.2 (see the table above for where these bytes are from).
const IEEE_KEY: &str = "c0c1c2c3 c4c5c6c7 c8c9cacb cccdcecf";

/// Seal at `level`, compare header, payload and MIC with the published secured
/// frame, and open it again.
fn frame(level: SecurityLevel, nonce: &str, unsecured: &str, secured: &str, header: usize) {
    let ccm = AesCcm::new(&array(IEEE_KEY));
    let nonce: [u8; 13] = array(nonce);
    let (unsecured, secured) = (hex(unsecured), hex(secured));
    let mut payload = unsecured[header..].to_vec();
    let mut mic = vec![0; level.mic_len()];
    ccm.seal_level(level, &nonce, &unsecured[..header], &mut payload, &mut mic)
        .expect("sealed");
    let mut sent = unsecured[..header].to_vec();
    sent.extend_from_slice(&payload);
    sent.extend_from_slice(&mic);
    assert_eq!(sent, secured, "{level:?}");
    if level == SecurityLevel::Enc {
        // Counter mode is its own inverse.
        ccm.seal_level(level, &nonce, &unsecured[..header], &mut payload, &mut [])
            .expect("within limits");
        #[cfg(feature = "unauthenticated-decrypt")]
        {
            let mut again = secured[header..].to_vec();
            assert_eq!(
                ccm.decrypt_unauthenticated(level, &nonce, &mut again),
                Ok(())
            );
            assert_eq!(again, unsecured[header..], "{level:?}");
        }
    } else {
        assert_eq!(
            ccm.open_level(level, &nonce, &unsecured[..header], &mut payload, &mic),
            Ok(())
        );
    }
    assert_eq!(payload, unsecured[header..], "{level:?}");
}

/// Annex C.2.1: a beacon with MIC-64. The whole frame is header here.
#[test]
fn ieee_802_15_4_beacon_frame_mic_64() {
    frame(
        SecurityLevel::Mic64,
        "acde4800 00000001 00000005 02",
        "08d08421 43010000 000048de ac020500 000055cf 00005152 5354",
        "08d08421 43010000 000048de ac020500 000055cf 00005152 5354 223bc1ec 841ab553",
        26,
    );
}

/// The same frame with its beacon payload passed as payload: a MIC-only level
/// must give the same MIC and leave the bytes clear.
#[test]
fn a_mic_only_level_does_not_care_where_header_ends() {
    for split in 0..=26 {
        frame(
            SecurityLevel::Mic64,
            "acde4800 00000001 00000005 02",
            "08d08421 43010000 000048de ac020500 000055cf 00005152 5354",
            "08d08421 43010000 000048de ac020500 000055cf 00005152 5354 223bc1ec 841ab553",
            split,
        );
    }
}

/// Annex C.2.2: a data frame, encryption only.
#[test]
fn ieee_802_15_4_data_frame_enc() {
    frame(
        SecurityLevel::Enc,
        "acde4800 00000001 00000005 04",
        "69dc8421 43020000 000048de ac010000 000048de ac040500 0000 61626364",
        "69dc8421 43020000 000048de ac010000 000048de ac040500 0000 d43e022b",
        26,
    );
}

/// Annex C.2.3: a MAC command frame with ENC-MIC-64.
#[test]
fn ieee_802_15_4_command_frame_enc_mic_64() {
    frame(
        SecurityLevel::EncMic64,
        "acde4800 00000001 00000005 06",
        "2bdc8421 43020000 000048de acffff01 00000000 48deac06 05000000 01 ce",
        "2bdc8421 43020000 000048de acffff01 00000000 48deac06 05000000 01 d8 4fde5290 61f9c6f1",
        29,
    );
}
