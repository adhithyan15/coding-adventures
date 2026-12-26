//! Bounded, seeded, black-box fuzzing of the public interface (no coverage
//! instrumentation).
//!
//! The reference is [`reference`]: RFC 4493 written the plain way, in one
//! shot, on the `aes` crate's **table-based** `encrypt_block`, which shares no
//! code path with the fixed-work block the crate under test uses (both are this
//! repository's code; the published vectors are what tie them to the standards).
//! The other targets compare the crate with itself under different splits and
//! with altered inputs.

use coding_adventures_aes::encrypt_block;
use coding_adventures_aes_cmac::{aes_cmac, aes_cmac_prf_128, aes_cmac_verify, AesCmac, CmacError};
use coding_adventures_test_bootstrap::prng::SplitMix64;

const CASES: u64 = 20_000;
/// Fewer for the reference target: each case runs the slow table-based path too.
const REFERENCE_CASES: u64 = 10_000;

fn encrypt(key: &[u8; 16], block: u128) -> u128 {
    u128::from_be_bytes(encrypt_block(&block.to_be_bytes(), key).expect("16-byte key"))
}

/// AES-CMAC over the whole message in memory: subkeys, padding, CBC-MAC.
fn reference(key: &[u8; 16], message: &[u8]) -> [u8; 16] {
    let double = |v: u128| (v << 1) ^ if v >> 127 == 1 { 0x87 } else { 0 };
    let k1 = double(encrypt(key, 0));
    let mut padded = message.to_vec();
    let subkey = if !message.is_empty() && message.len().is_multiple_of(16) {
        k1
    } else {
        padded.push(0x80);
        padded.resize(padded.len().div_ceil(16) * 16, 0);
        double(k1)
    };
    let blocks = padded.len() / 16;
    let mut x = 0u128;
    for (i, block) in padded.chunks(16).enumerate() {
        let mut block = u128::from_be_bytes(block.try_into().expect("padded"));
        if i + 1 == blocks {
            block ^= subkey;
        }
        x = encrypt(key, x ^ block);
    }
    x.to_be_bytes()
}

/// A tag cut to `N` bytes is accepted; with one bit flipped it is refused.
fn truncated<const N: usize>(key: &[u8; 16], message: &[u8], full: &[u8; 16], bit: u64) {
    let mut tag: [u8; N] = full[..N].try_into().unwrap();
    let mut mac = AesCmac::new(key);
    mac.update(message);
    assert_eq!(mac.verify_truncated(&tag), Ok(()), "length {N}");
    let bit = (bit % (N as u64 * 8)) as usize;
    tag[bit / 8] ^= 1 << (bit % 8);
    let mut mac = AesCmac::new(key);
    mac.update(message);
    assert_eq!(
        mac.verify_truncated(&tag),
        Err(CmacError::TagMismatch),
        "length {N} bit {bit}"
    );
}

fn bytes(r: &mut SplitMix64, len: u64) -> Vec<u8> {
    (0..len).map(|_| r.next_u64() as u8).collect()
}

#[test]
fn agrees_with_the_table_based_reference() {
    let mut r = SplitMix64::new(0x38B);
    for case in 0..REFERENCE_CASES {
        let key: [u8; 16] = bytes(&mut r, 16).try_into().unwrap();
        // Whole blocks, short, medium, and now and then long.
        let len = match r.next_u64() % 4 {
            0 => 16 * (r.next_u64() % 6),
            1 => r.next_u64() % 34,
            2 => r.next_u64() % 200,
            _ if case % 500 == 0 => 4_096,
            _ => r.next_u64() % 66,
        };
        let message = bytes(&mut r, len);
        let expected = reference(&key, &message);
        assert_eq!(aes_cmac(&key, &message), expected, "one shot, case {case}");

        let mut mac = AesCmac::new(&key);
        let mut rest = &message[..];
        let widest = 2 + r.next_u64() % 50;
        while !rest.is_empty() {
            let take = ((r.next_u64() % widest) as usize).min(rest.len());
            mac.update(&rest[..take]);
            rest = &rest[take..];
        }
        assert_eq!(mac.finalize(), expected, "pieces, case {case}");

        // PRF keys: empty, 15, exactly 16, 17, and any other length.
        let key_len = match case % 5 {
            0 => 0,
            1 => 16,
            2 => 15,
            3 => 17,
            _ => r.next_u64() % 80,
        };
        let prf_key = bytes(&mut r, key_len);
        let derived: [u8; 16] = match prf_key.as_slice().try_into() {
            Ok(exact) => exact,
            Err(_) => reference(&[0; 16], &prf_key),
        };
        assert_eq!(
            aes_cmac_prf_128(&prf_key, &message),
            reference(&derived, &message),
            "PRF, case {case}"
        );

        let bit = r.next_u64();
        match 8 + case % 9 {
            8 => truncated::<8>(&key, &message, &expected, bit),
            9 => truncated::<9>(&key, &message, &expected, bit),
            10 => truncated::<10>(&key, &message, &expected, bit),
            11 => truncated::<11>(&key, &message, &expected, bit),
            12 => truncated::<12>(&key, &message, &expected, bit),
            13 => truncated::<13>(&key, &message, &expected, bit),
            14 => truncated::<14>(&key, &message, &expected, bit),
            15 => truncated::<15>(&key, &message, &expected, bit),
            _ => truncated::<16>(&key, &message, &expected, bit),
        }
    }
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
