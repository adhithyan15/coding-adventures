//! Bounded, seeded, black-box fuzzing of the public interface (no coverage
//! instrumentation).
//!
//! The reference is [`reference`]: CCM\* written the plain way from SP 800-38C
//! appendix A, whole message in memory, on the `aes` crate's **table-based**
//! `encrypt_block`, which shares no code with the fixed-work block or the mode
//! code under test (both are this repository's code; the published vectors are
//! what tie them to the standards).

use coding_adventures_aes::encrypt_block;
use coding_adventures_aes_ccm::{AesCcm, CcmError, SecurityLevel};
use coding_adventures_test_bootstrap::prng::SplitMix64;

const CASES: u64 = 10_000;

fn bytes(r: &mut SplitMix64, len: u64) -> Vec<u8> {
    (0..len).map(|_| r.next_u64() as u8).collect()
}

/// Ciphertext and `m`-byte tag (`m` may be 0).
fn reference(
    key: &[u8; 16],
    nonce: &[u8],
    aad: &[u8],
    plain: &[u8],
    m: usize,
) -> (Vec<u8>, Vec<u8>) {
    let encrypt = |block: [u8; 16]| encrypt_block(&block, key).expect("16-byte key");
    let l = 15 - nonce.len();
    let be = |v: usize| (v as u64).to_be_bytes()[8 - l..].to_vec();
    let counter = |i: usize| {
        let mut a = vec![l as u8 - 1];
        a.extend_from_slice(nonce);
        a.extend(be(i));
        encrypt(a.try_into().expect("16 bytes"))
    };
    let mut b = vec![l as u8 - 1];
    if !aad.is_empty() {
        b[0] |= 0x40;
    }
    if m > 0 {
        b[0] |= (((m - 2) / 2) as u8) << 3;
    }
    b.extend_from_slice(nonce);
    b.extend(be(plain.len()));
    if !aad.is_empty() {
        if aad.len() < 0xff00 {
            b.extend((aad.len() as u16).to_be_bytes());
        } else {
            b.extend([0xff, 0xfe]);
            b.extend((aad.len() as u32).to_be_bytes());
        }
        b.extend_from_slice(aad);
        b.resize(b.len().div_ceil(16) * 16, 0);
    }
    b.extend_from_slice(plain);
    b.resize(b.len().div_ceil(16) * 16, 0);
    let mut x = [0u8; 16];
    for block in b.chunks(16) {
        x = encrypt(std::array::from_fn(|i| x[i] ^ block[i]));
    }
    let s0 = counter(0);
    let tag = (0..m).map(|i| x[i] ^ s0[i]).collect();
    let cipher = plain
        .iter()
        .enumerate()
        .map(|(i, p)| p ^ counter(i / 16 + 1)[i % 16])
        .collect();
    (cipher, tag)
}

/// Mostly short, so every block boundary is hit often; some long.
fn length(r: &mut SplitMix64, case: u64) -> u64 {
    match r.next_u64() % 4 {
        0 => 16 * (r.next_u64() % 4),
        1 => r.next_u64() % 20,
        _ if case.is_multiple_of(500) => 5_000,
        _ => r.next_u64() % 70,
    }
}

fn ccm_case<const M: usize>(
    key: &[u8; 16],
    nonce: &[u8],
    aad: &[u8],
    plain: &[u8],
    r: &mut SplitMix64,
) {
    let ccm = AesCcm::new(key);
    let (cipher, tag) = reference(key, nonce, aad, plain, M);
    let mut buffer = plain.to_vec();
    let mine: [u8; M] = ccm.seal(nonce, aad, &mut buffer).expect("within limits");
    assert_eq!((&buffer, &mine[..]), (&cipher, &tag[..]));
    let mut bad = mine;
    let bit = (r.next_u64() % (M as u64 * 8)) as usize;
    bad[bit / 8] ^= 1 << (bit % 8);
    assert_eq!(
        ccm.open(nonce, aad, &mut buffer, &bad),
        Err(CcmError::TagMismatch)
    );
    assert_eq!(buffer, cipher);
    assert_eq!(ccm.open(nonce, aad, &mut buffer, &mine), Ok(()));
    assert_eq!(buffer, plain);
}

#[test]
fn ccm_agrees_with_the_reference() {
    let mut r = SplitMix64::new(0x3610);
    for case in 0..CASES {
        let key: [u8; 16] = bytes(&mut r, 16).try_into().unwrap();
        let nonce = bytes(&mut r, 7 + case % 7);
        let a = length(&mut r, case);
        let aad = bytes(&mut r, a);
        let p = length(&mut r, case);
        let plain = bytes(&mut r, p);
        match 4 + 2 * (r.next_u64() % 7) {
            4 => ccm_case::<4>(&key, &nonce, &aad, &plain, &mut r),
            6 => ccm_case::<6>(&key, &nonce, &aad, &plain, &mut r),
            8 => ccm_case::<8>(&key, &nonce, &aad, &plain, &mut r),
            10 => ccm_case::<10>(&key, &nonce, &aad, &plain, &mut r),
            12 => ccm_case::<12>(&key, &nonce, &aad, &plain, &mut r),
            14 => ccm_case::<14>(&key, &nonce, &aad, &plain, &mut r),
            _ => ccm_case::<16>(&key, &nonce, &aad, &plain, &mut r),
        }
    }
}

#[test]
fn every_level_agrees_with_the_reference_and_refuses_a_flipped_bit() {
    let mut r = SplitMix64::new(0x802154);
    for case in 0..CASES {
        let key: [u8; 16] = bytes(&mut r, 16).try_into().unwrap();
        let nonce: [u8; 13] = bytes(&mut r, 13).try_into().unwrap();
        let h = length(&mut r, case);
        let header = bytes(&mut r, h);
        let p = length(&mut r, case);
        let plain = bytes(&mut r, p);
        let level = SecurityLevel::from_bits(1 + (case % 7) as u8).unwrap();
        let m = level.mic_len();

        let (cipher, tag) = if level.encrypts() {
            reference(&key, &nonce, &header, &plain, m)
        } else {
            let whole = [&header[..], &plain].concat();
            let (_, tag) = reference(&key, &nonce, &whole, &[], m);
            (plain.clone(), tag)
        };
        let ccm = AesCcm::new(&key);
        let mut payload = plain.clone();
        let mut mic = vec![0; m];
        ccm.seal_level(level, &nonce, &header, &mut payload, &mut mic)
            .expect("within limits");
        assert_eq!((&payload, &mic), (&cipher, &tag), "case {case}");

        if level == SecurityLevel::Enc {
            #[cfg(feature = "unauthenticated-decrypt")]
            {
                let mut again = payload.clone();
                assert_eq!(
                    ccm.decrypt_unauthenticated(level, &nonce, &mut again),
                    Ok(())
                );
                assert_eq!(again, plain);
            }
            // Counter mode is its own inverse.
            ccm.seal_level(level, &nonce, &header, &mut payload, &mut [])
                .expect("within limits");
            assert_eq!(payload, plain);
            continue;
        }
        // One flipped bit anywhere in header, payload or MIC.
        let mut header_bad = header.clone();
        let mut payload_bad = payload.clone();
        let mut mic_bad = mic.clone();
        let total = (header.len() + payload.len() + mic.len()) as u64 * 8;
        let mut bit = (r.next_u64() % total) as usize;
        for field in [&mut header_bad, &mut payload_bad, &mut mic_bad] {
            if bit < field.len() * 8 {
                field[bit / 8] ^= 1 << (bit % 8);
                break;
            }
            bit -= field.len() * 8;
        }
        let before = payload_bad.clone();
        assert_eq!(
            ccm.open_level(level, &nonce, &header_bad, &mut payload_bad, &mic_bad),
            Err(CcmError::TagMismatch),
            "case {case}"
        );
        assert_eq!(payload_bad, before);
        assert_eq!(
            ccm.open_level(level, &nonce, &header, &mut payload, &mic),
            Ok(())
        );
        assert_eq!(payload, plain);
    }
}

/// Associated data around 0xfeff/0xff00, where its length prefix changes from
/// two bytes to `ff fe` and four. Each case is some 4,000 blocks and slow in a
/// debug build, so there are only four: the last short-form length, the first
/// long one, and one sampled within 64 bytes on each side. The other targets
/// stop at 5,000 bytes.
#[test]
fn associated_data_around_the_long_length_form_agrees_with_the_reference() {
    let mut r = SplitMix64::new(0xff00);
    let below = 0xfeff - 1 - r.next_u64() % 64;
    let above = 0xff00 + 1 + r.next_u64() % 64;
    let lengths = [0xfeff, 0xff00, below, above];
    for a in lengths {
        let key: [u8; 16] = bytes(&mut r, 16).try_into().unwrap();
        let nonce: [u8; 13] = bytes(&mut r, 13).try_into().unwrap();
        let aad = bytes(&mut r, a);
        let p = r.next_u64() % 40;
        let plain = bytes(&mut r, p);
        ccm_case::<8>(&key, &nonce, &aad, &plain, &mut r);

        // A MIC-only level: header and payload together make up the length.
        let (header, payload) = aad.split_at(aad.len() - 100);
        let (_, tag) = reference(&key, &nonce, &aad, &[], 8);
        let ccm = AesCcm::new(&key);
        let mut clear = payload.to_vec();
        let mut mic = [0; 8];
        ccm.seal_level(SecurityLevel::Mic64, &nonce, header, &mut clear, &mut mic)
            .expect("within limits");
        assert_eq!(&mic[..], &tag[..], "length {a}");
        assert_eq!(
            ccm.open_level(SecurityLevel::Mic64, &nonce, header, &mut clear, &mic),
            Ok(())
        );
    }
}
