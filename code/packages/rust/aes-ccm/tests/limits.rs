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
            assert_eq!(ccm.decrypt_unauthenticated(&nonce, &mut payload), Ok(()));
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
    assert_eq!(ccm.decrypt_unauthenticated(&nonce, &mut over), long);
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
        (CcmError::TagMismatch, "AES-CCM tag mismatch"),
    ] {
        assert_eq!(error.to_string(), text);
    }
}
