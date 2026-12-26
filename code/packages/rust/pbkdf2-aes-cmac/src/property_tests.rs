//! The numbered properties, each checked on random cases and checked again with
//! its defect switched on, which must falsify it; and the bounded differential
//! fuzzing of the algorithm.
//!
//! Where an independent answer is needed it is [`reference`]: PBKDF2 written the
//! plain way over a CMAC written here on the `aes` crate's **table-based**
//! block, which shares no code with the path under test. These tests call the
//! private `fill` so that they can use tiny iteration counts.

use std::panic::RefUnwindSafe;
use std::string::{String, ToString};
use std::vec;
use std::vec::Vec;

use coding_adventures_aes::encrypt_block;
use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;

use crate::flaws::{with_flaws, Flaws};
use crate::*;

const SEED: u64 = 0x23712;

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

fn bytes(r: &mut SplitMix64, len: usize) -> Vec<u8> {
    (0..len).map(|_| r.next_u64() as u8).collect()
}

/// AES-CMAC over a whole message, table-based: subkeys, padding, CBC-MAC.
fn cmac(key: &[u8; 16], message: &[u8]) -> [u8; 16] {
    let encrypt = |block: u128| {
        u128::from_be_bytes(encrypt_block(&block.to_be_bytes(), key).expect("16-byte key"))
    };
    let double = |v: u128| (v << 1) ^ if v >> 127 == 1 { 0x87 } else { 0 };
    let k1 = double(encrypt(0));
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
        x = encrypt(x ^ block);
    }
    x.to_be_bytes()
}

/// RFC 8018 section 5.2, block by block, with no limits.
fn reference(password: &[u8], salt: &[u8], iterations: u32, len: usize) -> Vec<u8> {
    let key: [u8; 16] = match password.try_into() {
        Ok(exact) => exact,
        Err(_) => cmac(&[0; 16], password),
    };
    let mut out = Vec::new();
    let mut index = 0u32;
    while out.len() < len {
        index += 1;
        let mut u = cmac(&key, &[salt, &index.to_be_bytes()].concat());
        let mut t = u128::from_be_bytes(u);
        for _ in 1..iterations {
            u = cmac(&key, &u);
            t ^= u128::from_be_bytes(u);
        }
        out.extend_from_slice(&t.to_be_bytes());
    }
    out.truncate(len);
    out
}

/// Run `fill` with parameters drawn from the case, and compare.
fn agrees(case: u64, password_len: usize, iterations: u32, out_len: usize) -> bool {
    let mut r = SplitMix64::new(case);
    let password = bytes(&mut r, password_len);
    let salt_len = (r.next_u64() % 41) as usize;
    let salt = bytes(&mut r, salt_len);
    let mut out = vec![0u8; out_len];
    fill(&password, &salt, iterations, &mut out);
    out == reference(&password, &salt, iterations, out_len)
}

/// PB-P1: every `U` is XORed into the block.
#[test]
fn p1_every_step_of_the_chain_is_accumulated() {
    holds_and_kills(
        200,
        |&c| agrees(c, 20, 2 + (c % 6) as u32, 16),
        on(|f| f.keeps_only_the_last = true),
    );
}

/// PB-P2: blocks are numbered from 1, big-endian.
#[test]
fn p2_blocks_are_numbered_from_one() {
    holds_and_kills(
        200,
        |&c| agrees(c, 20, 1, 1 + (c % 64) as usize),
        on(|f| f.index_from_zero = true),
    );
}

/// PB-P3: exactly `iterations` PRF calls per block.
#[test]
fn p3_every_iteration_is_done() {
    holds_and_kills(
        200,
        |&c| agrees(c, 20, 2 + (c % 6) as u32, 16),
        on(|f| f.one_round_short = true),
    );
}

/// PB-P4: the PRF key step of RFC 4615, on both sides of 16 bytes.
#[test]
fn p4_a_sixteen_byte_password_is_the_key_itself() {
    holds_and_kills(
        200,
        |&c| agrees(c, 14 + (c % 5) as usize, 2, 16),
        on(|f| f.always_derives_the_key = true),
    );
}

/// PB-P5: every byte asked for is written, a short last block included.
#[test]
fn p5_the_whole_output_is_written() {
    holds_and_kills(
        200,
        |&c| agrees(c, 20, 1, 1 + (c % 64) as usize),
        on(|f| f.drops_the_partial_block = true),
    );
}

/// PB-P6: fewer than the floor is refused, and the floor itself is not.
#[test]
fn p6_the_iteration_floor() {
    holds_and_kills(
        1_000,
        |&c| {
            let below = (c % u64::from(MIN_ITERATIONS)) as u32;
            check(8, 8, below, 16) == Err(Pbkdf2Error::TooFewIterations)
                && check(8, 8, MIN_ITERATIONS, 16) == Ok(())
        },
        on(|f| f.floor_ignored = true),
    );
}

/// PB-P7: each ceiling is inclusive, and everything above it is refused.
#[test]
fn p7_the_ceilings() {
    holds_and_kills(
        1_000,
        |&c| {
            let over = 1 + (c % 1_000) as usize;
            check(
                MAX_PASSWORD_LEN,
                MAX_SALT_LEN,
                MAX_ITERATIONS,
                MAX_OUTPUT_LEN,
            ) == Ok(())
                && check(MAX_PASSWORD_LEN + over, 8, 1_000, 16) == Err(Pbkdf2Error::PasswordTooLong)
                && check(1, MAX_SALT_LEN + over, 1_000, 16) == Err(Pbkdf2Error::SaltTooLong)
                && check(1, 8, MAX_ITERATIONS + over as u32, 16)
                    == Err(Pbkdf2Error::TooManyIterations)
                && check(1, 8, 1_000, MAX_OUTPUT_LEN + over) == Err(Pbkdf2Error::OutputTooLong)
        },
        on(|f| f.ceilings_ignored = true),
    );
}

/// PB-P8: a refused call writes nothing.
#[test]
fn p8_a_refusal_leaves_the_output_alone() {
    holds_and_kills(
        1_000,
        |&c| {
            let mut out = [c as u8; 16];
            let refused = derive(b"password", b"saltsalt", (c % 999) as u32, &mut out);
            refused == Err(Pbkdf2Error::TooFewIterations) && out == [c as u8; 16]
        },
        on(|f| f.writes_before_checking = true),
    );
}

/// Bounded, seeded differential fuzzing of the whole algorithm: password
/// lengths around and beyond 16, any salt, small iteration counts, any output
/// length the public limit allows.
#[test]
fn ten_thousand_random_derivations_agree_with_the_reference() {
    let mut r = SplitMix64::new(0x8018);
    for case in 0..10_000u64 {
        let password_len = match case % 5 {
            0 => 16,
            1 => 15,
            2 => 17,
            3 => (r.next_u64() % 34) as usize,
            _ => (r.next_u64() % 200) as usize,
        };
        let iterations = 1 + (r.next_u64() % 4) as u32;
        let out_len = (r.next_u64() % 65) as usize;
        assert!(
            agrees(r.next_u64(), password_len, iterations, out_len),
            "case {case}"
        );
    }
}

/// Each error says what is wrong and nothing else.
#[test]
fn errors_are_named_and_carry_no_input() {
    let all = [
        Pbkdf2Error::EmptyPassword,
        Pbkdf2Error::PasswordTooLong,
        Pbkdf2Error::SaltTooShort,
        Pbkdf2Error::SaltTooLong,
        Pbkdf2Error::TooFewIterations,
        Pbkdf2Error::TooManyIterations,
        Pbkdf2Error::EmptyOutput,
        Pbkdf2Error::OutputTooLong,
    ];
    let mut texts: Vec<String> = all.iter().map(ToString::to_string).collect();
    assert!(texts.iter().all(|t| t.starts_with("PBKDF2: ")));
    texts.sort();
    texts.dedup();
    assert_eq!(texts.len(), all.len());
}
