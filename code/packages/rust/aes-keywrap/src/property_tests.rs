//! The numbered properties. Each is checked on random cases, and checked again
//! with its defect switched on, which must falsify it.
//!
//! Where a property needs an independent answer it uses [`reference`], a second
//! and deliberately plain transcription of RFC 3394 (it shares only the AES
//! block with the code under test).

use std::format;
use std::panic::RefUnwindSafe;
use std::string::String;
use std::vec;
use std::vec::Vec;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;

use crate::flaws::{with_flaws, Flaws};
use crate::*;

const CASES: usize = 2_000;
const SEED: u64 = 0x23430;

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

/// A random key and `units` units of key data.
fn draw(case: u64, at_least: u64, spread: u64) -> ([u8; 16], Vec<u8>) {
    let mut r = SplitMix64::new(case);
    let key = bytes(&mut r, 16).try_into().unwrap();
    let units = at_least + r.next_u64() % spread;
    let plain = bytes(&mut r, units * 8);
    (key, plain)
}

fn reference(key: &[u8; 16], plain: &[u8]) -> Vec<u8> {
    let n = plain.len() / 8;
    let mut r: Vec<u8> = plain.to_vec();
    let mut a = [0xa6_u8; 8];
    for step in 0..6 * n {
        let at = 8 * (step % n);
        let block: [u8; 16] = [&a[..], &r[at..at + 8]].concat().try_into().unwrap();
        let mut out = [0u8; 16];
        aes128_encrypt_block_fixed(&block, key, &mut out);
        let t = (step as u64 + 1).to_be_bytes();
        a = std::array::from_fn(|i| out[i] ^ t[i]);
        r[at..at + 8].copy_from_slice(&out[8..]);
    }
    [&a[..], &r].concat()
}

fn wrap(key: &[u8; 16], plain: &[u8]) -> Vec<u8> {
    let mut out = vec![0; plain.len() + 8];
    AesKw::new(key).wrap(plain, &mut out).unwrap();
    out
}

/// KW-P1: wrapping equals the reference.
#[test]
fn kw_p1_matches_the_reference() {
    holds_and_kills(
        CASES,
        |&case| {
            let (key, plain) = draw(case, 2, 10);
            wrap(&key, &plain) == reference(&key, &plain)
        },
        on(|f| f.one_pass = true),
    );
}

/// KW-P2: the step number is XORed in whole, past 255.
#[test]
fn kw_p2_the_step_number_is_not_one_byte() {
    holds_and_kills(
        40,
        |&case| {
            let (key, plain) = draw(case, 43, 20);
            let wrapped = wrap(&key, &plain);
            let mut back = vec![0; plain.len()];
            wrapped == reference(&key, &plain)
                && AesKw::new(&key).unwrap(&wrapped, &mut back) == Ok(())
                && back == plain
        },
        on(|f| f.step_one_byte = true),
    );
}

/// KW-P3: the whole check value is compared. A wrapped form is built whose
/// check value differs from the right one in one bit that is not in the first
/// byte, by unwrapping's own inverse: wrapping from another start value.
#[test]
fn kw_p3_the_whole_check_value_is_compared() {
    holds_and_kills(
        CASES,
        |&case| {
            let (key, plain) = draw(case, 2, 6);
            let bit = 8 + (case % 56) as u32;
            let n = plain.len() / 8;
            let mut r = plain.clone();
            let mut a = (0xa6a6_a6a6_a6a6_a6a6_u64 ^ (1 << (63 - bit))).to_be_bytes();
            for step in 0..6 * n {
                let at = 8 * (step % n);
                let block: [u8; 16] = [&a[..], &r[at..at + 8]].concat().try_into().unwrap();
                let mut out = [0u8; 16];
                aes128_encrypt_block_fixed(&block, &key, &mut out);
                let t = (step as u64 + 1).to_be_bytes();
                a = std::array::from_fn(|i| out[i] ^ t[i]);
                r[at..at + 8].copy_from_slice(&out[8..]);
            }
            let forged = [&a[..], &r].concat();
            let mut back = vec![0; plain.len()];
            AesKw::new(&key).unwrap(&forged, &mut back) == Err(KeyWrapError::Integrity)
        },
        on(|f| f.compares_first_byte_only = true),
    );
}

/// KW-P4: any flipped bit is refused, and then the output is all zeros.
#[test]
fn kw_p4_a_refused_unwrap_releases_nothing() {
    holds_and_kills(
        CASES,
        |&case| {
            let (key, plain) = draw(case, 2, 6);
            let mut wrapped = wrap(&key, &plain);
            let bit = SplitMix64::new(!case).next_u64() as usize % (wrapped.len() * 8);
            wrapped[bit / 8] ^= 1 << (bit % 8);
            let mut back = vec![0x5a; plain.len()];
            AesKw::new(&key).unwrap(&wrapped, &mut back) == Err(KeyWrapError::Integrity)
                && back.iter().all(|&b| b == 0)
        },
        on(|f| f.releases_on_failure = true),
    );
}

/// KW-P5 and KW-P6: the length rule, at both ends.
#[test]
fn kw_p5_only_whole_units_in_range() {
    let prop = |&case: &u64| {
        let near = [0, 8 * MAX_UNITS - 16, u64::MAX - 63][(case % 3) as usize];
        let len = near + (case >> 8) % 48;
        let ok = len.is_multiple_of(8) && len / 8 >= 2 && len / 8 < (1 << 54);
        units(len) == ok.then_some(len / 8).ok_or(KeyWrapError::InputLength)
    };
    holds_and_kills(CASES, prop, on(|f| f.partial_units_accepted = true));
    holds_and_kills(CASES, prop, on(|f| f.one_unit_accepted = true));
}

/// KW-P7: `Debug` shows nothing of the key.
#[test]
fn kw_p7_debug_is_redacted() {
    holds_and_kills(
        CASES,
        |&case| format!("{:?}", AesKw::new(&draw(case, 2, 1).0)) == "AesKw(..)",
        on(|f| f.debug_shows_the_key = true),
    );
}

#[test]
fn every_error_has_its_own_words() {
    let words = [
        format!("{}", KeyWrapError::InputLength),
        format!("{}", KeyWrapError::OutputLength),
        format!("{}", KeyWrapError::Integrity),
    ];
    for (i, word) in words.iter().enumerate() {
        assert!(!words[i + 1..].contains(word));
    }
}
