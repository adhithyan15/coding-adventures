//! Bounded, seeded, black-box fuzzing of the public interface (no coverage
//! instrumentation).
//!
//! The hash reference is [`reference`]: the construction written the plain way,
//! whole padded message in memory, on the `aes` crate's **table-based**
//! `encrypt_block`, which shares no code with the fixed-work block or the code
//! under test. The keyed-hash reference is the repository's generic `hmac`
//! crate over that hash. All of this is this repository's code; the published
//! vectors are what tie it to the specification.

use coding_adventures_aes::encrypt_block;
use coding_adventures_aes_mmo::{aes_mmo_hash, keyed_hash, AesMmo, InstallCode};
use coding_adventures_hmac::hmac;
use coding_adventures_test_bootstrap::prng::SplitMix64;

const CASES: u64 = 10_000;

fn bytes(r: &mut SplitMix64, len: u64) -> Vec<u8> {
    (0..len).map(|_| r.next_u64() as u8).collect()
}

fn reference(message: &[u8]) -> Vec<u8> {
    let bits = message.len() * 8;
    // Zeros so that the total ends on the right bit: 112 mod 128 before a
    // 16-bit length, 80 mod 128 before a 32-bit one and its 16 zero bits.
    let (target, tail) = if bits < 65_536 {
        (112, (bits as u16).to_be_bytes().to_vec())
    } else {
        let mut tail = (bits as u32).to_be_bytes().to_vec();
        tail.extend([0, 0]);
        (80, tail)
    };
    let zeros = (target + 128 - (bits + 1) % 128) % 128;
    let mut padded = message.to_vec();
    padded.push(0x80);
    padded.resize(padded.len() + (zeros - 7) / 8, 0);
    padded.extend(tail);
    assert!(padded.len().is_multiple_of(16));
    let mut state = vec![0u8; 16];
    for block in padded.chunks(16) {
        let block: [u8; 16] = block.try_into().expect("16 bytes");
        let out = encrypt_block(&block, &state).expect("16-byte key");
        state = out.iter().zip(block).map(|(a, b)| a ^ b).collect();
    }
    state
}

/// Mostly short, so every block boundary is hit often; some around the change
/// of padding.
fn length(r: &mut SplitMix64, case: u64) -> u64 {
    match r.next_u64() % 4 {
        0 => 16 * (r.next_u64() % 4) + 12 + r.next_u64() % 6,
        1 => r.next_u64() % 20,
        _ if case.is_multiple_of(200) => 8_180 + r.next_u64() % 40,
        _ => r.next_u64() % 100,
    }
}

#[test]
fn hash_agrees_with_the_reference_however_it_is_split() {
    let mut r = SplitMix64::new(0x23429);
    for case in 0..CASES {
        let len = length(&mut r, case);
        let message = bytes(&mut r, len);
        let expected = reference(&message);
        assert_eq!(aes_mmo_hash(&message).unwrap().to_vec(), expected, "{len}");
        let cut = r.next_u64() as usize % (message.len() + 1);
        let mut hash = AesMmo::new();
        hash.update(&message[..cut]);
        hash.update(&message[cut..]);
        assert_eq!(
            hash.finalize().unwrap().to_vec(),
            expected,
            "{len} at {cut}"
        );
    }
}

#[test]
fn keyed_hash_agrees_with_the_generic_hmac() {
    let mut r = SplitMix64::new(0x198);
    for case in 0..CASES {
        // Keys of 1 to 40 bytes: the generic crate is given no empty key.
        let k = 1 + r.next_u64() % 40;
        let key = bytes(&mut r, k);
        let len = length(&mut r, case);
        let message = bytes(&mut r, len);
        let expected = hmac(reference, 16, &key, &message);
        assert_eq!(
            keyed_hash(&key, &message).unwrap().to_vec(),
            expected,
            "key {k}, message {len}"
        );
    }
}

/// Arbitrary bytes are parsed without panic, and a key comes out only for a
/// listed length whose CRC holds (the chance of a random one holding is 2^-16
/// a case).
#[test]
fn any_bytes_parse_or_are_refused() {
    let mut r = SplitMix64::new(0x1021);
    for _ in 0..CASES {
        let len = r.next_u64() % 25;
        let input = bytes(&mut r, len);
        if let Ok(code) = InstallCode::parse(&input) {
            assert!(matches!(len, 8 | 10 | 14 | 18));
            assert_eq!(code.link_key().to_vec(), reference(&input));
        }
    }
}
