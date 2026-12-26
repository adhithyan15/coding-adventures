//! The numbered properties, each checked on random cases and checked again with
//! its defect switched on, which must falsify it.
//!
//! `PRV-P1` to `PRV-P4` and `PRV-P39` are the specification's (section 15),
//! with the defects it names. `PC-1` to `PC-5` are this crate's own.

use std::format;
use std::panic::{catch_unwind, AssertUnwindSafe, RefUnwindSafe};
use std::string::String;
use std::vec;
use std::vec::Vec;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;

use crate::flaws::{with_flaws, Flaws};
use crate::fragment::{split, Fragment, Reassembler, TIMEOUT_MS};
use crate::handshake::{Handshake, U16List};
use crate::reply::{decode_ok_body, ErrorReply, Info, Status};
use crate::request::{Request, Security, SetCredentials, SET_CREDENTIALS_LEN};
use crate::sealed::Sealed;
use crate::*;

const CASES: usize = 2_000;
const SEED: u64 = 0x23383;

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

fn bytes(r: &mut SplitMix64, len: usize) -> Vec<u8> {
    (0..len).map(|_| r.next_u64() as u8).collect()
}

fn below(r: &mut SplitMix64, n: u64) -> usize {
    (r.next_u64() % n) as usize
}

/// A valid `SetCredentials` message.
fn credentials_message(case: u64) -> Vec<u8> {
    let mut r = SplitMix64::new(case);
    let txn: [u8; 16] = bytes(&mut r, 16).try_into().unwrap();
    let ssid_len = 1 + below(&mut r, 32);
    let ssid = bytes(&mut r, ssid_len);
    let security = [
        Security::Open,
        Security::Wpa2Personal,
        Security::Wpa3Personal,
    ][below(&mut r, 3)];
    let length = match security {
        Security::Open => 0,
        _ => 8 + below(&mut r, 56),
    };
    let passphrase = vec![b'k'; length];
    let request = Request::SetCredentials(SetCredentials {
        txn: &txn,
        ssid: &ssid,
        security,
        passphrase: &passphrase,
        hidden: r.next_u64() & 1 == 1,
        required_checks: r.next_u64() as u8,
    });
    let mut out = [0u8; 256];
    let n = request.encode(&mut out).expect("valid");
    out[..n].to_vec()
}

/// A body of fields, as bytes.
fn body(fields: &[(u8, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (tag, value) in fields {
        out.push(*tag);
        out.extend_from_slice(&u16::try_from(value.len()).unwrap().to_be_bytes());
        out.extend_from_slice(value);
    }
    out
}

fn message(kind: u8, fields: &[(u8, &[u8])]) -> Vec<u8> {
    [vec![kind], body(fields)].concat()
}

/// PRV-P1: what is encoded decodes to the same value and bytes, and the same
/// fields in another order are refused.
#[test]
fn prv_p1_one_encoding_per_value() {
    holds_and_kills(
        |&c| {
            let original = credentials_message(c);
            let read = Request::decode(&original).expect("valid");
            let mut again = [0u8; 256];
            let n = read.value.encode(&mut again).expect("valid");
            let same = read.skipped == 0 && again[..n] == original[..];
            // The first two fields, swapped.
            let mut reader = SplitMix64::new(c);
            let share = bytes(&mut reader, 65);
            let confirm = bytes(&mut reader, 32);
            let swapped = message(0x04, &[(2, &confirm), (1, &share)]);
            let twice = message(0x05, &[(1, &confirm), (1, &confirm)]);
            same && Handshake::decode(&swapped) == Err(CodecError::Malformed)
                && Handshake::decode(&twice) == Err(CodecError::Malformed)
        },
        on(|f| f.accepts_unordered_tags = true),
    );
}

/// PRV-P2: a length is checked before it is used: no input makes a decoder
/// panic.
#[test]
fn prv_p2_no_input_makes_a_decoder_panic() {
    holds_and_kills(
        |&c| {
            let mut r = SplitMix64::new(c);
            let len = below(&mut r, 80);
            let mut input = bytes(&mut r, len);
            if let Some(first) = input.first_mut() {
                *first = [1, 2, 3, 4, 5, 0x0f, 0x10, 0x20, 0x21, 0x24, 0x3f][below(&mut r, 11)];
            }
            if input.len() > 3 {
                input[1] = 1;
                input[2] = 0;
            }
            catch_unwind(AssertUnwindSafe(|| {
                let _ = Handshake::decode(&input);
                let _ = Request::decode(&input);
                let _ = ErrorReply::decode(&input);
                let _ = Info::decode_body(&input);
                let _ = Status::decode_body(&input);
                let _ = decode_ok_body(&input);
                let _ = Sealed::decode(&input);
                let _ = Fragment::decode(&input);
            }))
            .is_ok()
        },
        on(|f| f.trusts_a_length = true),
    );
}

/// PRV-P3: an unknown critical tag is refused; an unknown optional one is
/// skipped and counted.
#[test]
fn prv_p3_critical_and_optional_tags() {
    holds_and_kills(
        |&c| {
            let txn = [7u8; 16];
            let tag = 2 + (c % 254) as u8;
            let input = message(0x25, &[(1, &txn), (tag, b"?")]);
            let read = Request::decode(&input);
            match tag >= 0x80 {
                true => {
                    read == Ok(Decoded {
                        value: Request::Apply { txn: &txn },
                        skipped: 1,
                    })
                }
                false => read == Err(CodecError::Malformed),
            }
        },
        on(|f| f.unknown_is_optional = true),
    );
}

/// PRV-P4: any order and any duplication of the fragments gives the sent
/// message; a conflicting fragment gives nothing.
#[test]
fn prv_p4_reassembly_is_exact_or_nothing() {
    holds_and_kills(
        |&c| {
            let mut r = SplitMix64::new(c);
            let len = 1 + below(&mut r, 200);
            let sent = bytes(&mut r, len);
            let size = 20 + below(&mut r, 30);
            let mut parts: Vec<Vec<u8>> = split(&sent, c as u16, size)
                .expect("fits")
                .map(|f| {
                    let mut out = [0u8; 64];
                    let n = f.encode(&mut out).expect("fits");
                    out[..n].to_vec()
                })
                .collect();
            for i in (1..parts.len()).rev() {
                parts.swap(i, below(&mut r, i as u64 + 1));
            }
            let mut whole = Reassembler::new();
            let mut got = None;
            for (i, part) in parts.iter().enumerate() {
                // Every part but the last is delivered twice.
                let twice = if i + 1 < parts.len() { 2 } else { 1 };
                for _ in 0..twice {
                    if let Ok(Some(m)) = whole.push(part, 0) {
                        got = Some(m.to_vec());
                    }
                }
            }
            let exact = got == Some(sent);
            // Two parts, then the first again with one byte changed.
            let mut other = Reassembler::new();
            let first = [0x50, 0, 1, 0, 3, c as u8];
            let mut changed = first;
            changed[5] ^= 1;
            let conflict = other.push(&first, 0) == Ok(None)
                && other.push(&changed, 0) == Err(CodecError::Malformed)
                && other.deadline().is_none();
            exact && conflict
        },
        on(|f| f.accepts_a_conflict = true),
    );
}

/// PRV-P39: every `SetCredentials` is 192 bytes, whatever its lengths, and no
/// other length is read.
#[test]
fn prv_p39_set_credentials_has_one_length() {
    holds_and_kills(
        |&c| {
            let txn = [1u8; 16];
            let mut r = SplitMix64::new(c);
            let ssid = vec![b'n'; 1 + below(&mut r, 32)];
            let passphrase = vec![b'0'; 8 + below(&mut r, 57)];
            let request = Request::SetCredentials(SetCredentials {
                txn: &txn,
                ssid: &ssid,
                security: Security::Wpa2Personal,
                passphrase: &passphrase,
                hidden: false,
                required_checks: 0,
            });
            let mut out = [0u8; 256];
            let n = request.encode(&mut out).expect("valid");
            let longer = [&out[..n], &body(&[(0x90, b"")])].concat();
            n == SET_CREDENTIALS_LEN
                && Request::decode(&out[..n]).map(|d| d.value) == Ok(request)
                && Request::decode(&longer) == Err(CodecError::Malformed)
        },
        on(|f| f.padding_from_passphrase = true),
    );
}

/// PC-1: every bounded value is refused outside its bounds, by the decoder.
#[test]
fn pc_1_values_outside_their_bounds_are_refused() {
    holds_and_kills(
        |&c| {
            let n = (c % 300) as usize;
            let filler = vec![b'a'; n];
            let seconds = [(c % 256) as u8];
            let identify = Request::decode(&message(0x21, &[(1, &seconds)])).is_ok();
            let list = U16List::from_be_bytes(&filler).is_ok();
            let info = body(&[(1, &filler), (2, b"1"), (3, &[0; 4]), (4, &[0])]);
            let class = (c % 7) as u8;
            let reply = message(
                0x02,
                &[
                    (1, &[0, 1]),
                    (2, &[0, 1]),
                    (3, &[0; 8]),
                    (4, &[0; 16]),
                    (5, &filler),
                    (6, &[0; 4]),
                    (7, &[0, 1]),
                    (8, &[0, 1]),
                    (9, &[class]),
                ],
            );
            let sealed = [vec![0x10], vec![0; 16], filler.clone()].concat();
            let many: Vec<u8> = (0..n.min(100))
                .flat_map(|i| [0x80 + i as u8, 0, 0])
                .collect();
            identify == (seconds[0] <= 30)
                && list == ((2..=16).contains(&n) && n.is_multiple_of(2))
                && Info::decode_body(&info).is_ok() == (1..=32).contains(&n)
                && Handshake::decode(&reply).is_ok()
                    == ((16..=32).contains(&n) && (class == 1 || class == 2))
                && Sealed::decode(&sealed).is_ok() == (n >= 17)
                && decode_ok_body(&many).is_ok() == (n.min(100) <= MAX_FIELDS)
                && Fragment::decode(&[0x50, 0, 0, (c % 5) as u8, ((c / 7) % 5) as u8]).is_ok()
                    == ((c % 5) < (c / 7) % 5)
        },
        on(|f| f.values_unchecked = true),
    );
}

/// PC-2: nothing longer than a message is read or cut up.
#[test]
fn pc_2_nothing_longer_than_a_message() {
    holds_and_kills(
        |&c| {
            let over = MAX_MESSAGE_LEN + 1 + (c % 500) as usize;
            let long = vec![0x80u8; over];
            let sealed = [vec![0x10], vec![0; over]].concat();
            let datagram = [vec![0x50, 0, 0, 0, 1], long.clone()].concat();
            Handshake::decode(&long) == Err(CodecError::TooLarge)
                && Request::decode(&long) == Err(CodecError::TooLarge)
                && ErrorReply::decode(&long) == Err(CodecError::TooLarge)
                && Info::decode_body(&long) == Err(CodecError::TooLarge)
                && Status::decode_body(&long) == Err(CodecError::TooLarge)
                && decode_ok_body(&long) == Err(CodecError::TooLarge)
                && Sealed::decode(&sealed) == Err(CodecError::TooLarge)
                && Fragment::decode(&datagram) == Err(CodecError::TooLarge)
                && split(&long, 0, 100).err() == Some(CodecError::TooLarge)
        },
        on(|f| f.no_size_limit = true),
    );
}

/// PC-3: a partial message is kept for five seconds and not longer.
#[test]
fn pc_3_a_partial_message_expires() {
    holds_and_kills(
        |&c| {
            let start = c % 1_000_000;
            let wait = TIMEOUT_MS - 3 + c % 7;
            let mut r = Reassembler::new();
            let first = r.push(&[0x50, 0, 0, 0, 2, 1], start) == Ok(None);
            let due = r.deadline() == Some(start + TIMEOUT_MS + 1);
            let second = r.push(&[0x50, 0, 0, 1, 2, 2], start + wait);
            let kept = second == Ok(Some(&[1u8, 2][..]));
            first && due && kept == (wait <= TIMEOUT_MS)
        },
        on(|f| f.never_expires = true),
    );
}

/// PC-4: after a partial message is given up, none of its bytes remain.
#[test]
fn pc_4_discarded_bytes_are_wiped() {
    holds_and_kills(
        |&c| {
            let mut r = SplitMix64::new(c);
            let mut whole = Reassembler::new();
            let mut datagram = vec![0x50, 0, 0, 0, 2];
            let len = 1 + below(&mut r, 100);
            datagram.extend(bytes(&mut r, len).iter().map(|b| b | 1));
            let held = whole.push(&datagram, 0) == Ok(None) && whole.held[..len] != vec![0; len];
            match c % 3 {
                0 => whole.clear(),
                1 => whole.expire(TIMEOUT_MS + 1),
                _ => {
                    let _ = whole.push(&[0x50, 0, 9, 0, 2], 0);
                }
            }
            held && whole.held.iter().all(|&b| b == 0)
        },
        on(|f| f.keeps_reassembly_bytes = true),
    );
}

/// PC-5: no `Debug` text holds a network name, a passphrase or held bytes.
#[test]
fn pc_5_debug_shows_no_contents() {
    holds_and_kills(
        |&c| {
            let message = credentials_message(c);
            let read = Request::decode(&message).expect("valid");
            let mut whole = Reassembler::new();
            let part = [0x50, 0, 0, 0, 2, 0xab, 0xcd];
            let _ = whole.push(&part, 0);
            format!("{:?}", read.value) == "SetCredentials(SetCredentials(..))"
                && format!("{whole:?}") == "Reassembler(..)"
        },
        on(|f| f.debug_shows_secrets = true),
    );
}

/// The reassembler wipes a finished message when the next datagram comes.
#[test]
fn a_finished_message_is_wiped_by_the_next_call() {
    let mut r = Reassembler::default();
    assert_eq!(
        r.push(&[0x50, 0, 0, 0, 1, 9, 9], 0),
        Ok(Some(&[9u8, 9][..]))
    );
    assert_eq!(&r.whole[..2], &[9, 9]);
    assert!(r.push(b"noise", 0).is_err());
    assert!(r.whole.iter().all(|&b| b == 0));
}
