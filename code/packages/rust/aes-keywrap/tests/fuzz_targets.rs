//! Bounded, seeded, black-box fuzzing of the public interface (no coverage
//! instrumentation).
//!
//! The reference is [`reference_wrap`]: the **other** description of the wrap
//! in RFC 3394 section 2.2.1 (the one on a flat array indexed by step), on the
//! `aes` crate's **table-based** `encrypt_block`, which shares no code with the
//! fixed-work block or the code under test (both are this repository's code;
//! the published vectors are what tie them to the standards).

use coding_adventures_aes::encrypt_block;
use coding_adventures_aes_keywrap::{AesKw, KeyWrapError};
use coding_adventures_test_bootstrap::prng::SplitMix64;

const CASES: u64 = 10_000;

fn bytes(r: &mut SplitMix64, len: u64) -> Vec<u8> {
    (0..len).map(|_| r.next_u64() as u8).collect()
}

fn reference_wrap(key: &[u8; 16], plain: &[u8]) -> Vec<u8> {
    let n = plain.len() / 8;
    let mut r: Vec<u64> = plain
        .chunks(8)
        .map(|c| u64::from_be_bytes(c.try_into().expect("8 bytes")))
        .collect();
    let mut a = 0xa6a6_a6a6_a6a6_a6a6_u64;
    for step in 0..6 * n {
        let block = ((u128::from(a) << 64) | u128::from(r[step % n])).to_be_bytes();
        let out = encrypt_block(&block, key).expect("16-byte key");
        let out = u128::from_be_bytes(out);
        a = (out >> 64) as u64 ^ (step as u64 + 1);
        r[step % n] = out as u64;
    }
    std::iter::once(a)
        .chain(r)
        .flat_map(u64::to_be_bytes)
        .collect()
}

#[test]
fn wrap_agrees_with_the_reference_and_unwraps() {
    let mut r = SplitMix64::new(0x3394);
    for case in 0..CASES {
        let key: [u8; 16] = bytes(&mut r, 16).try_into().unwrap();
        // Mostly short; some past 42 units, where the step count needs a
        // second byte.
        let units = if case.is_multiple_of(100) {
            43 + r.next_u64() % 30
        } else {
            2 + r.next_u64() % 12
        };
        let plain = bytes(&mut r, units * 8);
        let kw = AesKw::new(&key);
        let mut wrapped = vec![0; plain.len() + 8];
        kw.wrap(&plain, &mut wrapped).expect("within limits");
        assert_eq!(wrapped, reference_wrap(&key, &plain), "case {case}");
        let mut back = vec![0; plain.len()];
        assert_eq!(kw.unwrap(&wrapped, &mut back), Ok(()));
        assert_eq!(back, plain);

        // One flipped bit anywhere is refused and releases nothing.
        let bit = (r.next_u64() % (wrapped.len() as u64 * 8)) as usize;
        wrapped[bit / 8] ^= 1 << (bit % 8);
        assert_eq!(
            kw.unwrap(&wrapped, &mut back),
            Err(KeyWrapError::Integrity),
            "case {case} bit {bit}"
        );
        assert!(back.iter().all(|&b| b == 0));
    }
}

/// Any input and output lengths: an answer, never a panic.
#[test]
fn any_lengths_are_answered() {
    let mut r = SplitMix64::new(0x38f);
    let kw = AesKw::new(&[9; 16]);
    for _ in 0..CASES {
        let n = r.next_u64() % 80;
        let input = bytes(&mut r, n);
        let m = r.next_u64() % 90;
        let mut out = vec![0x5a; m as usize];
        let fits = n.is_multiple_of(8) && n >= 16;
        match kw.wrap(&input, &mut out) {
            Ok(()) => assert!(fits && m == n + 8),
            Err(KeyWrapError::InputLength) => assert!(!fits),
            Err(KeyWrapError::OutputLength) => assert!(fits && m != n + 8),
            Err(KeyWrapError::Integrity) => panic!("wrapping checks nothing"),
        }
        let mut out = vec![0x5a; m as usize];
        let fits = n.is_multiple_of(8) && n >= 24;
        match kw.unwrap(&input, &mut out) {
            Ok(()) => panic!("random bytes do not unwrap"),
            Err(KeyWrapError::InputLength) => assert!(!fits),
            Err(KeyWrapError::OutputLength) => assert!(fits && m + 8 != n),
            Err(KeyWrapError::Integrity) => assert!(fits && out.iter().all(|&b| b == 0)),
        }
    }
}
