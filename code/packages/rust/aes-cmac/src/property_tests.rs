//! The numbered properties. Each is checked on random cases, and checked again
//! with its defect switched on, which must falsify it.
//!
//! Where a property needs an independent answer it uses [`reference`], a second
//! and deliberately plain transcription of RFC 4493 section 2 (it shares only
//! the AES block with the code under test).

use std::format;
use std::panic::RefUnwindSafe;
use std::string::String;
use std::vec::Vec;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;

use crate::flaws::{with_flaws, Flaws};
use crate::*;

const CASES: usize = 10_000;
const SEED: u64 = 0x23428;

/// `prop` holds for every case, and some case shows the defect.
fn holds_and_kills(prop: impl Fn(&u64) -> bool + RefUnwindSafe, defect: Flaws) {
    let options = PbtOptions {
        num_tests: CASES,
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

/// A key and a message of 0 to 80 bytes drawn from the case number.
fn draw(case: u64) -> ([u8; 16], Vec<u8>, SplitMix64) {
    let mut r = SplitMix64::new(case);
    let mut key = [0u8; 16];
    key.iter_mut().for_each(|b| *b = r.next_u64() as u8);
    let len = (r.next_u64() % 81) as usize;
    let message = (0..len).map(|_| r.next_u64() as u8).collect();
    (key, message, r)
}

/// RFC 4493 written the slow way: subkeys as 128-bit integers, the whole
/// message in memory.
fn reference(key: &[u8; 16], message: &[u8]) -> [u8; 16] {
    let encrypt = |block: u128| {
        let mut out = [0u8; 16];
        aes128_encrypt_block_fixed(&block.to_be_bytes(), key, &mut out);
        u128::from_be_bytes(out)
    };
    let dbl = |v: u128| (v << 1) ^ if v >> 127 == 1 { 0x87 } else { 0 };
    let k1 = dbl(encrypt(0));
    let k2 = dbl(k1);
    let blocks = message.len().div_ceil(16).max(1);
    let (head, tail) = message.split_at((blocks - 1) * 16);
    let mut x = 0u128;
    for block in head.chunks(16) {
        x = encrypt(x ^ u128::from_be_bytes(block.try_into().unwrap()));
    }
    let mut last = [0u8; 16];
    last[..tail.len()].copy_from_slice(tail);
    let subkey = if tail.len() == 16 {
        k1
    } else {
        last[tail.len()] = 0x80;
        k2
    };
    encrypt(x ^ u128::from_be_bytes(last) ^ subkey).to_be_bytes()
}

/// CM-P1: subkey doubling is multiplication by x in GF(2^128) as section 2.3
/// defines it.
#[test]
fn cm_p1_doubling() {
    holds_and_kills(
        |&case| {
            let mut r = SplitMix64::new(case);
            let v = (u128::from(r.next_u64()) << 64) | u128::from(r.next_u64());
            let mut block = v.to_be_bytes();
            double(&mut block);
            let expected = (v << 1) ^ if v >> 127 == 1 { 0x87 } else { 0 };
            u128::from_be_bytes(block) == expected
        },
        on(|f| f.reduction_always = true),
    );
}

/// CM-P2: the one-shot tag equals the reference for every length, the empty
/// message included.
#[test]
fn cm_p2_matches_the_reference() {
    holds_and_kills(
        |&case| {
            let (key, message, _) = draw(case);
            aes_cmac(&key, &message) == reference(&key, &message)
        },
        on(|f| f.empty_is_complete = true),
    );
}

/// CM-P3: any split into pieces, empty pieces included, gives the one-shot tag.
#[test]
fn cm_p3_chunking_does_not_matter() {
    holds_and_kills(
        |&case| {
            let (key, message, mut r) = draw(case);
            let mut mac = AesCmac::new(&key);
            let mut rest = &message[..];
            while !rest.is_empty() {
                let take = ((r.next_u64() % 20) as usize).min(rest.len());
                mac.update(&rest[..take]);
                rest = &rest[take..];
            }
            mac.finalize() == reference(&key, &message)
        },
        on(|f| f.new_piece_overwrites = true),
    );
}

/// CM-P4: padding holds nothing left over from an earlier block.
#[test]
fn cm_p4_padding_is_clean() {
    holds_and_kills(
        |&case| {
            let (key, message, _) = draw(case);
            let mut long = message.clone();
            long.resize(long.len() + 16, 0xa5);
            // Feed block by block so the buffer is reused.
            let mut mac = AesCmac::new(&key);
            long.chunks(16).for_each(|c| mac.update(c));
            mac.finalize() == reference(&key, &long)
        },
        on(|f| f.stale_padding = true),
    );
}

/// CM-P5: the right tag is accepted; a tag or message with any one bit flipped
/// is refused.
#[test]
fn cm_p5_any_bit_flip_is_refused() {
    holds_and_kills(
        |&case| {
            let (key, mut message, mut r) = draw(case);
            let tag = aes_cmac(&key, &message);
            let bit = (r.next_u64() % 128) as usize;
            let mut bad_tag = tag;
            bad_tag[bit / 8] ^= 1 << (bit % 8);
            let tag_refused =
                aes_cmac_verify(&key, &message, &bad_tag) == Err(CmacError::TagMismatch);
            let accepted = aes_cmac_verify(&key, &message, &tag) == Ok(());
            let message_refused = message.is_empty() || {
                let at = (r.next_u64() % (message.len() as u64 * 8)) as usize;
                message[at / 8] ^= 1 << (at % 8);
                aes_cmac_verify(&key, &message, &tag) == Err(CmacError::TagMismatch)
            };
            accepted && tag_refused && message_refused
        },
        on(|f| f.compares_first_byte_only = true),
    );
}

/// CM-P6: a truncated tag is the leading bytes of the full tag, for every
/// permitted length.
#[test]
fn cm_p6_truncation_keeps_the_leading_bytes() {
    fn check<const N: usize>(key: &[u8; 16], message: &[u8]) -> bool {
        let full = reference(key, message);
        let cut: [u8; N] = full[..N].try_into().unwrap();
        let mut mac = AesCmac::new(key);
        mac.update(message);
        let mut bad = cut;
        bad[N - 1] ^= 1;
        let mut other = AesCmac::new(key);
        other.update(message);
        mac.verify_truncated(&cut) == Ok(())
            && other.verify_truncated(&bad) == Err(CmacError::TagMismatch)
    }
    holds_and_kills(
        |&case| {
            let (key, message, mut r) = draw(case);
            match r.next_u64() % 4 {
                0 => check::<8>(&key, &message),
                1 => check::<10>(&key, &message),
                2 => check::<12>(&key, &message),
                _ => check::<16>(&key, &message),
            }
        },
        on(|f| f.truncates_the_tail = true),
    );
}

/// CM-P7: the PRF uses a 16-byte key as it is and derives any other.
#[test]
fn cm_p7_prf_key_derivation() {
    holds_and_kills(
        |&case| {
            let (key, message, mut r) = draw(case);
            let vk: Vec<u8> = (0..r.next_u64() % 40).map(|_| r.next_u64() as u8).collect();
            let derived = reference(&[0; 16], &vk);
            let k: &[u8; 16] = match vk.as_slice().try_into() {
                Ok(exact) => exact,
                Err(_) => &derived,
            };
            aes_cmac_prf_128(&vk, &message) == reference(k, &message)
                && aes_cmac_prf_128(&key, &message) == reference(&key, &message)
        },
        on(|f| f.prf_always_derives = true),
    );
}

/// CM-P8: `Debug` of a computation shows nothing of the key or the state.
#[test]
fn cm_p8_debug_is_redacted() {
    holds_and_kills(
        |&case| {
            let (key, message, _) = draw(case);
            let mut mac = AesCmac::new(&key);
            mac.update(&message);
            format!("{mac:?}") == "AesCmac(..)"
        },
        on(|f| f.debug_shows_the_key = true),
    );
}
