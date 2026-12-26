//! The numbered properties. Each is checked on random cases, and checked again
//! with its defect switched on, which must falsify it.
//!
//! Where a property needs an independent answer it uses [`reference`], a second
//! and deliberately plain transcription of SP 800-38C appendix A (it shares
//! only the AES block with the code under test).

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
const SEED: u64 = 0x23427;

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

fn bytes(r: &mut SplitMix64, len: u64) -> Vec<u8> {
    (0..len).map(|_| r.next_u64() as u8).collect()
}

/// A random key, nonce (7 to 13 bytes), associated data and payload.
struct Case {
    key: [u8; 16],
    nonce: Vec<u8>,
    aad: Vec<u8>,
    payload: Vec<u8>,
    r: SplitMix64,
}

fn draw(case: u64) -> Case {
    let mut r = SplitMix64::new(case);
    let key = bytes(&mut r, 16).try_into().unwrap();
    let n = 7 + r.next_u64() % 7;
    let nonce = bytes(&mut r, n);
    let a = r.next_u64() % 40;
    let aad = bytes(&mut r, a);
    let p = r.next_u64() % 40;
    let payload = bytes(&mut r, p);
    Case {
        key,
        nonce,
        aad,
        payload,
        r,
    }
}

/// CCM with `M` = 8, the whole formatted message in memory. Returns
/// ciphertext and tag.
fn reference(key: &[u8; 16], nonce: &[u8], aad: &[u8], payload: &[u8]) -> (Vec<u8>, [u8; 8]) {
    let encrypt = |block: &[u8]| {
        let mut out = [0u8; 16];
        aes128_encrypt_block_fixed(block.try_into().unwrap(), key, &mut out);
        out
    };
    let l = 15 - nonce.len();
    let be = |v: usize, width: usize| (v as u64).to_be_bytes()[8 - width..].to_vec();
    let mut b = vec![(if aad.is_empty() { 0 } else { 64 }) + 8 * 3 + l as u8 - 1];
    b.extend_from_slice(nonce);
    b.extend(be(payload.len(), l));
    if !aad.is_empty() {
        b.extend(be(aad.len(), 2));
        b.extend_from_slice(aad);
        b.resize(b.len().div_ceil(16) * 16, 0);
    }
    b.extend_from_slice(payload);
    b.resize(b.len().div_ceil(16) * 16, 0);
    let mut x = [0u8; 16];
    for block in b.chunks(16) {
        let mixed: Vec<u8> = x.iter().zip(block).map(|(a, b)| a ^ b).collect();
        x = encrypt(&mixed);
    }
    let stream = |i: usize| {
        let mut a = vec![l as u8 - 1];
        a.extend_from_slice(nonce);
        a.extend(be(i, l));
        encrypt(&a)
    };
    let s0 = stream(0);
    let tag = std::array::from_fn(|i| x[i] ^ s0[i]);
    let out = payload
        .iter()
        .enumerate()
        .map(|(i, p)| p ^ stream(i / 16 + 1)[i % 16])
        .collect();
    (out, tag)
}

/// CCM-P1: `seal` equals the reference for every nonce length, with and without
/// associated data.
#[test]
fn ccm_p1_matches_the_reference() {
    let prop = |&case: &u64| {
        let mut c = draw(case);
        if case % 3 == 0 {
            c.aad.clear();
        }
        let expected = reference(&c.key, &c.nonce, &c.aad, &c.payload);
        let tag = AesCcm::new(&c.key).seal::<8>(&c.nonce, &c.aad, &mut c.payload);
        tag == Ok(expected.1) && c.payload == expected.0
    };
    holds_and_kills(prop, on(|f| f.data_flag_always_set = true));
    holds_and_kills(prop, on(|f| f.tag_not_encrypted = true));
}

/// CCM-P2: associated data and payload are padded separately.
#[test]
fn ccm_p2_padding_between_data_and_payload() {
    holds_and_kills(
        |&case| {
            let mut c = draw(case);
            let expected = reference(&c.key, &c.nonce, &c.aad, &c.payload);
            let tag = AesCcm::new(&c.key).seal::<8>(&c.nonce, &c.aad, &mut c.payload);
            tag == Ok(expected.1)
        },
        on(|f| f.no_padding_after_data = true),
    );
}

/// CCM-P3: the length prefix of the associated data takes the form SP 800-38C
/// gives it, up to 2^64 - 1.
#[test]
fn ccm_p3_associated_data_length_forms() {
    holds_and_kills(
        |&case| {
            let mut r = SplitMix64::new(case);
            let a = match case % 4 {
                0 => 0xff00 - 8 + r.next_u64() % 264,
                1 => r.next_u64() % 0xff00,
                2 => 0x1_0000 + r.next_u64() % u64::from(u32::MAX - 0x1_0000),
                _ => r.next_u64() | (1 << 32),
            };
            let (out, used) = aad_prefix(a);
            let expected: Vec<u8> = if a == 0 {
                vec![]
            } else if a < 65280 {
                vec![(a >> 8) as u8, a as u8]
            } else if a < 1 << 32 {
                [&[0xff, 0xfe][..], &(a as u32).to_be_bytes()].concat()
            } else {
                [&[0xff, 0xff][..], &a.to_be_bytes()].concat()
            };
            out[..used] == expected[..]
        },
        on(|f| f.short_form_for_long_data = true),
    );
}

/// CCM-P4: any single bit flipped in the nonce, associated data, ciphertext or
/// tag is refused.
#[test]
fn ccm_p4_any_bit_flip_is_refused() {
    holds_and_kills(
        |&case| {
            let mut c = draw(case);
            let ccm = AesCcm::new(&c.key);
            let mut tag = ccm
                .seal::<8>(&c.nonce, &c.aad, &mut c.payload)
                .expect("sealed");
            let total = c.nonce.len() + c.aad.len() + c.payload.len() + tag.len();
            let mut bit = (c.r.next_u64() % (total as u64 * 8)) as usize;
            for field in [&mut c.nonce[..], &mut c.aad, &mut c.payload, &mut tag] {
                if bit < field.len() * 8 {
                    field[bit / 8] ^= 1 << (bit % 8);
                    break;
                }
                bit -= field.len() * 8;
            }
            ccm.open(&c.nonce, &c.aad, &mut c.payload, &tag) == Err(CcmError::TagMismatch)
        },
        on(|f| f.compares_first_byte_only = true),
    );
}

/// CCM-P5: `open` gives back the payload, and a refused `open` changes nothing.
#[test]
fn ccm_p5_nothing_is_written_before_the_tag_matches() {
    holds_and_kills(
        |&case| {
            let c = draw(case);
            let ccm = AesCcm::new(&c.key);
            let mut sealed = c.payload.clone();
            let tag = ccm
                .seal::<16>(&c.nonce, &c.aad, &mut sealed)
                .expect("sealed");
            let mut bad = tag;
            bad[0] ^= 1;
            let mut buffer = sealed.clone();
            let refused = ccm.open(&c.nonce, &c.aad, &mut buffer, &bad);
            let untouched = buffer == sealed;
            let opened = ccm.open(&c.nonce, &c.aad, &mut buffer, &tag);
            refused == Err(CcmError::TagMismatch)
                && untouched
                && opened == Ok(())
                && buffer == c.payload
        },
        on(|f| f.decrypts_before_checking = true),
    );
}

/// CCM-P6: nonce and payload lengths are accepted exactly within the limits.
#[test]
fn ccm_p6_length_limits() {
    holds_and_kills(
        |&case| {
            let mut r = SplitMix64::new(case);
            let n = (r.next_u64() % 17) as usize;
            let len = match case % 3 {
                0 => r.next_u64(),
                1 => r.next_u64() % 0x2_0000,
                _ => {
                    let l = 15 - n.clamp(7, 13) as u32;
                    (u64::MAX >> (64 - 8 * l)).saturating_add(r.next_u64() % 3) - 1
                }
            };
            let expected = if !(7..=13).contains(&n) {
                Err(CcmError::NonceLength)
            } else if u128::from(len) >= 1u128 << (8 * (15 - n)) {
                Err(CcmError::PayloadTooLong)
            } else {
                Ok(())
            };
            check_lengths(n, len) == expected
        },
        on(|f| f.payload_length_unchecked = true),
    );
}

/// CCM-P7: the counter fills all `L` bytes of the counter block.
#[test]
fn ccm_p7_counter_width() {
    holds_and_kills(
        |&case| {
            let mut c = draw(case);
            let l = 15 - c.nonce.len();
            let i = c.r.next_u64() % 0x1_0000;
            let mut expected = vec![l as u8 - 1];
            expected.extend_from_slice(&c.nonce);
            expected.extend_from_slice(&i.to_be_bytes()[8 - l..]);
            counter_block(&c.nonce, i)[..] == expected[..]
        },
        on(|f| f.counter_one_byte = true),
    );
}

/// CCM-P8: a MIC-only level leaves the payload clear and still authenticates
/// every bit of it.
#[test]
fn ccm_p8_mic_only_covers_the_payload() {
    holds_and_kills(
        |&case| {
            let mut c = draw(case);
            c.payload.push(0);
            let nonce = [case as u8; 13];
            let level = [
                SecurityLevel::Mic32,
                SecurityLevel::Mic64,
                SecurityLevel::Mic128,
            ][(case % 3) as usize];
            let ccm = AesCcm::new(&c.key);
            let mut mic = vec![0; level.mic_len()];
            let mut payload = c.payload.clone();
            let sealed = ccm.seal_level(level, &nonce, &c.aad, &mut payload, &mut mic);
            let clear = payload == c.payload;
            let opened = ccm.open_level(level, &nonce, &c.aad, &mut payload, &mic);
            let bit = (c.r.next_u64() % (payload.len() as u64 * 8)) as usize;
            payload[bit / 8] ^= 1 << (bit % 8);
            let refused = ccm.open_level(level, &nonce, &c.aad, &mut payload, &mic);
            sealed == Ok(()) && clear && opened == Ok(()) && refused == Err(CcmError::TagMismatch)
        },
        on(|f| f.mic_only_skips_payload = true),
    );
}

/// CCM-P9: level 4 encrypts like the other encrypting levels, and nothing is
/// ever "opened" without a MIC.
#[test]
fn ccm_p9_encryption_only_is_never_opened() {
    holds_and_kills(
        |&case| {
            let c = draw(case);
            let nonce = [case as u8; 13];
            let ccm = AesCcm::new(&c.key);
            let mut only = c.payload.clone();
            let sealed = ccm.seal_level(SecurityLevel::Enc, &nonce, &c.aad, &mut only, &mut []);
            let mut both = c.payload.clone();
            let mut mic = [0; 4];
            let with_mic =
                ccm.seal_level(SecurityLevel::EncMic32, &nonce, &c.aad, &mut both, &mut mic);
            let same = only == both;
            let mut buffer = only.clone();
            let opened = ccm.open_level(SecurityLevel::Enc, &nonce, &c.aad, &mut buffer, &[]);
            let untouched = buffer == only;
            // Counter mode is its own inverse.
            let plain = ccm.seal_level(SecurityLevel::Enc, &nonce, &c.aad, &mut only, &mut []);
            sealed == Ok(())
                && with_mic == Ok(())
                && same
                && opened == Err(CcmError::Unauthenticated)
                && untouched
                && plain == Ok(())
                && only == c.payload
        },
        on(|f| f.open_accepts_no_mic = true),
    );
}

/// CCM-P10: `Debug` shows nothing of the key.
#[test]
fn ccm_p10_debug_is_redacted() {
    holds_and_kills(
        |&case| format!("{:?}", AesCcm::new(&draw(case).key)) == "AesCcm(..)",
        on(|f| f.debug_shows_the_key = true),
    );
}

/// CCM-P11: `decrypt_unauthenticated` decrypts level 4 and refuses every level
/// that has a MIC, writing nothing.
#[cfg(feature = "unauthenticated-decrypt")]
#[test]
fn ccm_p11_unauthenticated_decryption_is_level_4_only() {
    holds_and_kills(
        |&case| {
            let c = draw(case);
            let nonce = [case as u8; 13];
            let level = SecurityLevel::from_bits(1 + (case % 7) as u8).expect("1 to 7");
            let ccm = AesCcm::new(&c.key);
            let mut sealed = c.payload.clone();
            let mut none = [];
            ccm.seal_level(SecurityLevel::Enc, &nonce, &c.aad, &mut sealed, &mut none)
                .expect("sealed");
            let mut buffer = sealed.clone();
            let outcome = ccm.decrypt_unauthenticated(level, &nonce, &mut buffer);
            if level == SecurityLevel::Enc {
                outcome == Ok(()) && buffer == c.payload
            } else {
                outcome == Err(CcmError::LevelHasMic) && buffer == sealed
            }
        },
        on(|f| f.unauthenticated_takes_any_level = true),
    );
}
