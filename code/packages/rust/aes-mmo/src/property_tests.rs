//! The numbered properties. Each is checked on random cases, and checked again
//! with its defect switched on, which must falsify it.
//!
//! Where a property needs an independent answer it uses [`reference`], a second
//! and deliberately plain transcription of the construction: the whole padded
//! message in memory (it shares only the AES block with the code under test).

use std::format;
use std::panic::RefUnwindSafe;
use std::string::String;
use std::vec::Vec;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;

use crate::flaws::{with_flaws, Flaws};
use crate::*;

const CASES: usize = 2_000;
const SEED: u64 = 0x23429;

/// `prop` holds for every case, and some case shows the defect.
fn holds_and_kills(cases: usize, prop: impl Fn(&u64) -> bool + RefUnwindSafe, defect: Flaws) {
    let options = PbtOptions {
        num_tests: cases,
        max_retries: 100,
        max_shrink_steps: 0,
        is_ci: true,
    };
    let check = || {
        check_property(
            SEED,
            &options,
            |r: &mut SplitMix64| Ok::<u64, String>(r.next_u64()),
            &prop,
            |v, _| (v, 0),
        )
    };
    let sound = check();
    assert!(matches!(sound, Verdict::Pass), "{sound:?}");
    let killed = with_flaws(defect, check);
    assert!(!matches!(killed, Verdict::Pass), "{defect:?} survived");
}

fn on(set: fn(&mut Flaws)) -> Flaws {
    let mut flaws = Flaws::default();
    set(&mut flaws);
    flaws
}

fn bytes(r: &mut SplitMix64, len: u64) -> Vec<u8> {
    (0..len).map(|_| r.next_u64() as u8).collect()
}

/// A random message of `at_least..at_least + spread` bytes.
fn message(case: u64, at_least: u64, spread: u64) -> Vec<u8> {
    let mut r = SplitMix64::new(case);
    let len = at_least + r.next_u64() % spread;
    bytes(&mut r, len)
}

fn reference(message: &[u8]) -> [u8; 16] {
    let bits = message.len() as u64 * 8;
    // Length field, and how many bytes follow the message's last zero.
    let tail: Vec<u8> = if bits < 1 << 16 {
        (bits as u16).to_be_bytes().to_vec()
    } else {
        [&(bits as u32).to_be_bytes()[..], &[0, 0]].concat()
    };
    let mut padded = message.to_vec();
    padded.push(0x80);
    while !(padded.len() + tail.len()).is_multiple_of(16) {
        padded.push(0);
    }
    padded.extend(tail);
    let mut state = [0u8; 16];
    for block in padded.chunks(16) {
        let mut out = [0u8; 16];
        aes128_encrypt_block_fixed(block.try_into().unwrap(), &state, &mut out);
        state = std::array::from_fn(|i| out[i] ^ block[i]);
    }
    state
}

/// MMO-P1: short messages hash as the reference does.
#[test]
fn mmo_p1_matches_the_reference() {
    holds_and_kills(
        CASES,
        |&case| {
            let m = message(case, 0, 80);
            aes_mmo_hash(&m) == Ok(reference(&m))
        },
        on(|f| f.no_feed_forward = true),
    );
}

/// MMO-P2: when the `1` bit leaves no room for the length, a block is added.
#[test]
fn mmo_p2_a_full_last_block_gets_one_more() {
    holds_and_kills(
        CASES,
        |&case| {
            // 14, 15 and 16 bytes into a block, and their neighbours.
            let m = message(case, 12, 6);
            aes_mmo_hash(&m) == Ok(reference(&m))
        },
        on(|f| f.no_extra_block = true),
    );
}

/// MMO-P3: from 2^16 bits on the length takes 32 bits.
#[test]
fn mmo_p3_long_messages_use_the_long_padding() {
    holds_and_kills(
        40,
        |&case| {
            let m = message(case, 8_185, 24);
            aes_mmo_hash(&m) == Ok(reference(&m))
        },
        on(|f| f.always_short_length = true),
    );
}

/// MMO-P4: the hash does not depend on how the message is cut into pieces.
#[test]
fn mmo_p4_any_split_gives_the_same_hash() {
    holds_and_kills(
        CASES,
        |&case| {
            let m = message(case, 0, 80);
            let mut r = SplitMix64::new(!case);
            let mut hash = AesMmo::default();
            let mut rest = &m[..];
            while !rest.is_empty() {
                let take = (1 + r.next_u64() as usize % 20).min(rest.len());
                hash.update(&rest[..take]);
                rest = &rest[take..];
            }
            hash.finalize() == aes_mmo_hash(&m)
        },
        on(|f| f.new_piece_overwrites = true),
    );
}

/// MMO-P5: the length limit is exact. No 512 MiB message is built: the count
/// of bytes so far is set directly.
#[test]
fn mmo_p5_too_long_is_refused() {
    holds_and_kills(
        CASES,
        |&case| {
            let over = case % 4;
            let mut hash = AesMmo::new();
            hash.length = MAX_MESSAGE_LEN - 2 + over;
            hash.finalize().is_ok() == (over <= 2)
        },
        on(|f| f.length_unchecked = true),
    );
    let mut endless = AesMmo::new();
    endless.length = u64::MAX;
    endless.update(b"more");
    assert_eq!(endless.finalize(), Err(MmoError::MessageTooLong));
}

/// MMO-P6: the keyed hash is HMAC, a key longer than a block hashed first.
#[test]
fn mmo_p6_keyed_hash_is_hmac_over_the_hash() {
    holds_and_kills(
        CASES,
        |&case| {
            let key = message(case, 0, 48);
            let m = message(!case, 0, 48);
            let mut k0 = if key.len() > 16 {
                reference(&key).to_vec()
            } else {
                key.clone()
            };
            k0.resize(16, 0);
            let pass = |pad: u8, m: &[u8]| {
                let mut all: Vec<u8> = k0.iter().map(|b| b ^ pad).collect();
                all.extend_from_slice(m);
                reference(&all)
            };
            let expected = pass(0x5c, &pass(0x36, &m));
            keyed_hash(&key, &m).map(|out| *out) == Ok(expected)
        },
        on(|f| f.long_key_truncated = true),
    );
}

/// MMO-P7: a keyed hash with any one bit flipped is refused.
#[test]
fn mmo_p7_a_flipped_bit_is_refused() {
    holds_and_kills(
        CASES,
        |&case| {
            let key = message(case, 16, 1);
            let m = message(!case, 0, 40);
            let mut received = *keyed_hash(&key, &m).unwrap();
            let sound = keyed_hash_verify(&key, &m, &received) == Ok(());
            let bit = (case % 128) as usize;
            received[bit / 8] ^= 1 << (bit % 8);
            sound && keyed_hash_verify(&key, &m, &received) == Err(MmoError::TagMismatch)
        },
        on(|f| f.compares_first_byte_only = true),
    );
}

/// The CRC written from the other end: bits taken one at a time through the
/// register `x^16 + x^12 + x^5 + 1`.
fn with_crc(code: &[u8]) -> Vec<u8> {
    let mut register = 0xffff_u16;
    for byte in code {
        for bit in 0..8 {
            let feedback = (register ^ u16::from(byte >> bit)) & 1;
            register >>= 1;
            if feedback == 1 {
                register ^= (1 << 15) | (1 << 10) | (1 << 3);
            }
        }
    }
    let mut all = code.to_vec();
    all.extend((!register).to_le_bytes());
    all
}

/// A valid install code of one of the four lengths.
fn code(case: u64) -> Vec<u8> {
    let mut r = SplitMix64::new(case);
    let len = [6, 8, 12, 16][(r.next_u64() % 4) as usize];
    with_crc(&bytes(&mut r, len))
}

/// MMO-P8: a valid code is taken; any one flipped bit is a CRC error.
#[test]
fn mmo_p8_a_damaged_code_is_refused() {
    holds_and_kills(
        CASES,
        |&case| {
            let mut c = code(case);
            let sound = InstallCode::parse(&c).is_ok();
            let bit = SplitMix64::new(!case).next_u64() as usize % (c.len() * 8);
            c[bit / 8] ^= 1 << (bit % 8);
            sound && InstallCode::parse(&c).err() == Some(InstallCodeError::Crc)
        },
        on(|f| f.crc_ignored = true),
    );
}

/// MMO-P9: only the four lengths are install codes, correct CRC or not.
#[test]
fn mmo_p9_only_the_listed_lengths() {
    holds_and_kills(
        CASES,
        |&case| {
            let len = case % 24;
            let c = with_crc(&message(case, len, 1));
            let listed = [8, 10, 14, 18].contains(&c.len());
            InstallCode::parse(&c).is_ok() == listed
                && (listed || InstallCode::parse(&c).err() == Some(InstallCodeError::Length))
                && InstallCode::parse(&c[..(case % 2) as usize]).err()
                    == Some(InstallCodeError::Length)
        },
        on(|f| f.any_code_length = true),
    );
}

/// MMO-P10: the link key is the hash of the code **and** its CRC.
#[test]
fn mmo_p10_the_link_key_covers_the_crc() {
    holds_and_kills(
        CASES,
        |&case| {
            let c = code(case);
            *InstallCode::parse(&c).unwrap().link_key() == reference(&c)
        },
        on(|f| f.link_key_without_crc = true),
    );
}

/// MMO-P11: `Debug` shows nothing secret.
#[test]
fn mmo_p11_debug_is_redacted() {
    holds_and_kills(
        CASES,
        |&case| {
            let c = code(case);
            let parsed = InstallCode::parse(&c).unwrap();
            let mut hash = AesMmo::new();
            hash.update(&c);
            format!("{parsed:?} {hash:?}") == "InstallCode(..) AesMmo(..)"
        },
        on(|f| f.debug_shows_secrets = true),
    );
}

#[test]
fn every_error_has_its_own_words() {
    let words = [
        format!("{}", MmoError::MessageTooLong),
        format!("{}", MmoError::TagMismatch),
        format!("{}", InstallCodeError::Length),
        format!("{}", InstallCodeError::Crc),
    ];
    for (i, word) in words.iter().enumerate() {
        assert!(!words[i + 1..].contains(word));
    }
}
