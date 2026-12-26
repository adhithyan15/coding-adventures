//! The public interface at its edges: every level, every typed error, and the
//! guarantee that an error writes nothing.

use coding_adventures_aes_ccm::{AesCcm, CcmError, SecurityLevel};

#[test]
fn security_levels_from_the_air() {
    use SecurityLevel::*;
    let all = [Mic32, Mic64, Mic128, Enc, EncMic32, EncMic64, EncMic128];
    assert_eq!(SecurityLevel::from_bits(0), None);
    for (level, bits) in all.into_iter().zip(1u8..) {
        assert_eq!(SecurityLevel::from_bits(bits), Some(level));
        assert_eq!(level.mic_len(), [0, 4, 8, 16][usize::from(bits & 3)]);
        assert_eq!(level.encrypts(), bits & 4 != 0);
    }
    for bits in 8..=u8::MAX {
        assert_eq!(SecurityLevel::from_bits(bits), None);
    }
}

#[test]
fn every_level_round_trips_and_checks_the_mic_length() {
    let ccm = AesCcm::new(&[9; 16]);
    let nonce = [3; 13];
    let plain = [0x5a; 33];
    for bits in 1..=7 {
        let level = SecurityLevel::from_bits(bits).unwrap();
        let mut payload = plain;
        let mut mic = vec![0; level.mic_len()];
        assert_eq!(
            ccm.seal_level(level, &nonce, b"header", &mut payload, &mut mic),
            Ok(())
        );
        assert_eq!(payload == plain, !level.encrypts(), "{level:?}");
        let sealed = payload;

        for wrong in [level.mic_len() + 1, level.mic_len().wrapping_sub(1)] {
            if wrong > 64 {
                continue;
            }
            let mut other = vec![0; wrong];
            assert_eq!(
                ccm.seal_level(level, &nonce, b"header", &mut payload, &mut other),
                Err(CcmError::MicLength)
            );
            let expected = if level == SecurityLevel::Enc {
                CcmError::Unauthenticated
            } else {
                CcmError::MicLength
            };
            assert_eq!(
                ccm.open_level(level, &nonce, b"header", &mut payload, &other),
                Err(expected)
            );
            assert_eq!(payload, sealed, "an error writes nothing");
        }

        if level == SecurityLevel::Enc {
            // Counter mode is its own inverse.
            ccm.seal_level(level, &nonce, b"header", &mut payload, &mut [])
                .expect("within limits");
        } else {
            assert_eq!(
                ccm.open_level(level, &nonce, b"other!", &mut payload, &mic),
                Err(CcmError::TagMismatch)
            );
            assert_eq!(payload, sealed);
            assert_eq!(
                ccm.open_level(level, &nonce, b"header", &mut payload, &mic),
                Ok(())
            );
        }
        assert_eq!(payload, plain);
    }
}

#[test]
fn nonce_and_payload_limits_are_typed_and_write_nothing() {
    let ccm = AesCcm::new(&[1; 16]);
    for n in [0, 1, 6, 14, 16, 64] {
        let mut payload = [7; 4];
        let nonce = vec![0; n];
        assert_eq!(
            ccm.seal::<8>(&nonce, &[], &mut payload),
            Err(CcmError::NonceLength)
        );
        assert_eq!(
            ccm.open(&nonce, &[], &mut payload, &[0; 8]),
            Err(CcmError::NonceLength)
        );
        assert_eq!(payload, [7; 4]);
    }
    // A 13-byte nonce leaves two length bytes: 65535 is the last that fits.
    let nonce = [0; 13];
    let mut most = vec![0u8; 0xffff];
    let tag = ccm.seal::<8>(&nonce, &[], &mut most).expect("fits");
    assert_eq!(ccm.open(&nonce, &[], &mut most, &tag), Ok(()));
    let mut over = vec![0u8; 0x1_0000];
    let long = Err(CcmError::PayloadTooLong);
    assert_eq!(
        ccm.seal::<8>(&nonce, &[], &mut over),
        Err(CcmError::PayloadTooLong)
    );
    assert_eq!(ccm.open(&nonce, &[], &mut over, &tag), long);
    for level in [SecurityLevel::Mic64, SecurityLevel::EncMic64] {
        let mut mic = [0; 8];
        assert_eq!(
            ccm.seal_level(level, &nonce, &[], &mut over, &mut mic),
            long
        );
        assert_eq!(ccm.open_level(level, &nonce, &[], &mut over, &mic), long);
    }
    assert!(over.iter().all(|&b| b == 0));
    // One byte less of nonce, and it fits.
    assert!(ccm.seal::<8>(&[0; 12], &[], &mut over).is_ok());
}

#[test]
fn errors_name_themselves_without_data() {
    for (error, text) in [
        (CcmError::NonceLength, "AES-CCM nonce length"),
        (
            CcmError::PayloadTooLong,
            "AES-CCM payload too long for the nonce length",
        ),
        (CcmError::MicLength, "AES-CCM* MIC length"),
        (
            CcmError::Unauthenticated,
            "AES-CCM* level without authentication",
        ),
        (CcmError::LevelHasMic, "AES-CCM* level has a MIC to check"),
        (CcmError::TagMismatch, "AES-CCM tag mismatch"),
    ] {
        assert_eq!(error.to_string(), text);
    }
}

/// The IEEE 802.15.4 nonce: source address, frame counter, security level.
fn ieee_nonce(level: SecurityLevel) -> [u8; 13] {
    let mut nonce = [0xac; 13];
    nonce[12] = 1
        + (0..7u8)
            .find(|&i| SecurityLevel::from_bits(i + 1) == Some(level))
            .expect("levels 1 to 7");
    nonce
}

/// Why the level belongs in the nonce. CCM\* does not bind it: a MIC-only frame
/// with header `H` and payload `P` is, byte for byte, the computation of an
/// encrypting frame with header `H||P` and no payload. With one nonce for both
/// levels the MIC of the first is accepted for the second.
#[test]
fn without_the_level_in_the_nonce_a_mic_only_frame_also_opens_as_an_encrypted_one() {
    use SecurityLevel::*;
    let ccm = AesCcm::new(&[4; 16]);
    let (header, payload) = (*b"header", *b"payload");
    let whole = *b"headerpayload";
    for (sent_as, read_as) in [(Mic32, EncMic32), (Mic64, EncMic64), (Mic128, EncMic128)] {
        // The mistake: one nonce, whatever the level.
        let nonce = [0xac; 13];
        let mut clear = payload;
        let mut mic = vec![0; sent_as.mic_len()];
        ccm.seal_level(sent_as, &nonce, &header, &mut clear, &mut mic)
            .expect("sealed");
        assert_eq!(
            ccm.open_level(read_as, &nonce, &whole, &mut [], &mic),
            Ok(()),
            "{sent_as:?} read as {read_as:?}: the ambiguity the rule is about"
        );

        // The rule: the nonces differ by level, and the MIC no longer carries
        // over, while the frame still opens as what it was sent as.
        let mut clear = payload;
        ccm.seal_level(sent_as, &ieee_nonce(sent_as), &header, &mut clear, &mut mic)
            .expect("sealed");
        assert_eq!(
            ccm.open_level(read_as, &ieee_nonce(read_as), &whole, &mut [], &mic),
            Err(CcmError::TagMismatch)
        );
        assert_eq!(
            ccm.open_level(sent_as, &ieee_nonce(sent_as), &header, &mut clear, &mic),
            Ok(())
        );
    }
}

/// The gated method: level 4 only, with its length check.
#[cfg(feature = "unauthenticated-decrypt")]
#[test]
fn unauthenticated_decryption_takes_level_4_and_nothing_else() {
    let ccm = AesCcm::new(&[1; 16]);
    let nonce = [0; 13];
    let mut payload = [0x5a; 33];
    ccm.seal_level(SecurityLevel::Enc, &nonce, &[], &mut payload, &mut [])
        .expect("sealed");
    let sealed = payload;
    for bits in [1, 2, 3, 5, 6, 7] {
        let level = SecurityLevel::from_bits(bits).unwrap();
        assert_eq!(
            ccm.decrypt_unauthenticated(level, &nonce, &mut payload),
            Err(CcmError::LevelHasMic)
        );
        assert_eq!(payload, sealed, "an error writes nothing");
    }
    assert_eq!(
        ccm.decrypt_unauthenticated(SecurityLevel::Enc, &nonce, &mut payload),
        Ok(())
    );
    assert_eq!(payload, [0x5a; 33]);
    let mut over = vec![0u8; 0x1_0000];
    assert_eq!(
        ccm.decrypt_unauthenticated(SecurityLevel::Enc, &nonce, &mut over),
        Err(CcmError::PayloadTooLong)
    );
    assert!(over.iter().all(|&b| b == 0));
}
