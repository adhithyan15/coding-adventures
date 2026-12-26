//! Bounded, seeded, black-box fuzzing of the public interface (no coverage
//! instrumentation). No reference implementation is linked: the checks compare
//! the crate with itself under different splits and with altered inputs. The
//! published vectors and the unit tests' second transcription of RFC 4493 are
//! what tie it to the standard.

use coding_adventures_aes_cmac::{aes_cmac, aes_cmac_prf_128, aes_cmac_verify, AesCmac, CmacError};
use coding_adventures_test_bootstrap::prng::SplitMix64;

const CASES: u64 = 20_000;

fn bytes(r: &mut SplitMix64, len: u64) -> Vec<u8> {
    (0..len).map(|_| r.next_u64() as u8).collect()
}

#[test]
fn any_split_agrees_and_any_single_bit_flip_is_refused() {
    let mut r = SplitMix64::new(0xC3AC);
    for case in 0..CASES {
        let key: [u8; 16] = bytes(&mut r, 16).try_into().unwrap();
        // Mostly short, so every boundary is hit often; some long.
        let len = if case % 100 == 0 {
            r.next_u64() % 4_096
        } else {
            r.next_u64() % 100
        };
        let mut message = bytes(&mut r, len);
        let tag = aes_cmac(&key, &message);

        let mut mac = AesCmac::new(&key);
        let mut rest = &message[..];
        while !rest.is_empty() {
            let take = ((r.next_u64() % 40) as usize).min(rest.len());
            mac.update(&rest[..take]);
            rest = &rest[take..];
        }
        assert_eq!(mac.verify(&tag), Ok(()), "case {case}");

        let bit = (r.next_u64() % 128) as usize;
        let mut bad = tag;
        bad[bit / 8] ^= 1 << (bit % 8);
        assert_eq!(
            aes_cmac_verify(&key, &message, &bad),
            Err(CmacError::TagMismatch),
            "case {case} tag bit {bit}"
        );
        if !message.is_empty() {
            let at = (r.next_u64() % (message.len() as u64 * 8)) as usize;
            message[at / 8] ^= 1 << (at % 8);
            assert_eq!(
                aes_cmac_verify(&key, &message, &tag),
                Err(CmacError::TagMismatch),
                "case {case} message bit {at}"
            );
        }
        let mut other = key;
        other[(r.next_u64() % 16) as usize] ^= 1 << (r.next_u64() % 8);
        assert_ne!(aes_cmac(&other, &message), aes_cmac(&key, &message));
    }
}

#[test]
fn the_prf_takes_any_key_length() {
    let mut r = SplitMix64::new(0x4615);
    for case in 0..CASES {
        let len = r.next_u64() % 64;
        let key = bytes(&mut r, len);
        let message_len = r.next_u64() % 64;
        let message = bytes(&mut r, message_len);
        let derived: [u8; 16] = match key.as_slice().try_into() {
            Ok(exact) => exact,
            Err(_) => aes_cmac(&[0; 16], &key),
        };
        assert_eq!(
            aes_cmac_prf_128(&key, &message),
            aes_cmac(&derived, &message),
            "case {case}"
        );
    }
}
