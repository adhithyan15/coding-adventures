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
use crate::handshake::{Handshake, Refuse, U16List};
use crate::reply::{ErrorReply, Reply, ScanPage, Status};
use crate::request::{Request, Security, SetCredentials, SET_CREDENTIALS_LEN};
use crate::scan::{ScanEntries, ScanEntry};
use crate::sealed::Sealed;
use crate::values::*;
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
        required_checks: RequiredChecks::from_bits((r.next_u64() % 8) as u8).unwrap(),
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
                *first = [
                    1, 2, 3, 4, 5, 0x0f, 0x10, 0x20, 0x21, 0x24, 0x30, 0x31, 0x32, 0x33, 0x3f,
                ][below(&mut r, 15)];
            }
            if input.len() > 3 {
                input[1] = 1;
                input[2] = 0;
            }
            catch_unwind(AssertUnwindSafe(|| {
                let _ = Handshake::decode(&input);
                let _ = Request::decode(&input);
                let _ = Reply::decode(&input);
                let _ = ScanEntries::from_bytes(&input);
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
                required_checks: RequiredChecks::NONE,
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
            // 1, 2, 3 and so on, cut to `n` bytes: a list but for its length.
            let ascending: Vec<u8> = (1..200u16).flat_map(u16::to_be_bytes).take(n).collect();
            let list = U16List::from_be_bytes(&ascending).is_ok();
            let info = message(0x31, &[(1, &filler), (2, b"1"), (3, &[0; 4]), (4, &[1])]);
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
                && Reply::decode(&info).is_ok() == (1..=32).contains(&n)
                && Handshake::decode(&reply).is_ok()
                    == ((16..=32).contains(&n) && (class == 1 || class == 2))
                && Sealed::decode(&sealed).is_ok() == (n >= 17)
                && Reply::decode(&[&[0x30][..], &many].concat()).is_ok()
                    == (n.min(100) <= MAX_FIELDS)
                && Fragment::decode(&[0x50, 0, 0, (c % 5) as u8, ((c / 7) % 5) as u8, 1]).is_ok()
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
                && Reply::decode(&long) == Err(CodecError::TooLarge)
                && ScanEntries::from_bytes(&long) == Err(CodecError::TooLarge)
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
                    let _ = whole.push(&[0x50, 0, 9, 0, 2, 0], 0);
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
            let entry = ScanEntry {
                ssid: b"seen",
                security: ScanSecurity::Open,
                signal_dbm: -40,
            };
            format!("{entry:?}") == "ScanEntry(..)"
                && format!("{:?}", read.value) == "SetCredentials(SetCredentials(..))"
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

/// The seven fields of a `Status`, by hand.
fn status_fields(
    phase: u8,
    stage: u8,
    error: u16,
    warnings: u16,
    confidence: u8,
    seconds: u16,
) -> [Vec<u8>; 7] {
    [
        vec![9; 16],
        vec![phase],
        vec![stage],
        error.to_be_bytes().to_vec(),
        warnings.to_be_bytes().to_vec(),
        vec![confidence],
        seconds.to_be_bytes().to_vec(),
    ]
}

/// A `Status` message without the field of tag `omit`.
fn status_message(fields: &[Vec<u8>; 7], omit: u8) -> Vec<u8> {
    let kept: Vec<(u8, &[u8])> = (1u8..)
        .zip(fields)
        .filter(|(tag, _)| *tag != omit)
        .map(|(tag, value)| (tag, &value[..]))
        .collect();
    message(0x33, &kept)
}

fn refused(input: &[u8]) -> bool {
    Reply::decode(input) == Err(CodecError::Malformed)
}

/// PRV-P46: an unassigned type, number or reserved bit is refused, never read
/// as some other value. Each kind of number is tried with every value near its
/// range.
#[test]
fn prv_p46_reserved_is_refused() {
    let property = |&c: &u64| {
        let v = c as u8;
        let numbers = CodeClass::from_wire(v).is_ok() == (1..=2).contains(&v)
            && TransportId::from_wire(v).is_ok() == (1..=3).contains(&v)
            && NetworkState::from_wire(v).is_ok() == (1..=5).contains(&v)
            && ScanState::from_wire(v).is_ok() == (1..=3).contains(&v)
            && ScanSecurity::from_wire(v).is_ok() == (v <= 3)
            && Phase::from_wire(v).is_ok() == (1..=6).contains(&v)
            && JoinStage::from_wire(v).is_ok() == (1..=6).contains(&v)
            && DetailConfidence::from_wire(v).is_ok() == (v <= 2);
        let code = c as u16 % 0x0600;
        let assigned = matches!(
            code,
            0x0101..=0x010e | 0x0201..=0x020d | 0x0301..=0x0307 | 0x0401
                | 0x0411..=0x0416 | 0x0418
        );
        let errors = ProvisionError::from_wire_code(code).is_ok() == assigned
            && ProvisionError::from_wire_code(code).map_or(true, |e| e.wire_code() == Some(code));
        let bit = 1u32 << (c % 32);
        let bits = Capabilities::from_bits(bit).is_ok() == (bit <= 0x10)
            && RequiredChecks::from_bits(v).is_ok() == (v <= 7)
            && Warnings::from_bits(bit as u16).is_ok() == ((bit as u16) <= 8);
        // A phase nobody assigned is not `Unknown`.
        let unknown = status_message(&status_fields(v, 0, 0, 0, 0, 0), 0);
        // (`RolledBack`, 6, needs an error and so is refused here.)
        let phase = Reply::decode(&unknown).is_ok() == (1..=5).contains(&v);
        let reply_type = ![0x30, 0x31, 0x32, 0x33, 0x3f].contains(&v);
        let types = !reply_type || refused(&[v]);
        numbers && errors && bits && phase && types
    };
    holds_and_kills(property, on(|f| f.reads_reserved_as_default = true));
    holds_and_kills(property, on(|f| f.ignores_reserved_bits = true));
}

/// PC-6: `Refuse` carries seconds with `RateLimited` and only then, 1 to 3600.
#[test]
fn pc_6_retry_after_only_with_rate_limited() {
    holds_and_kills(
        |&c| {
            let limited = c & 1 == 0;
            let code: u16 = if limited { 0x0107 } else { 0x0106 };
            let seconds = [0, 1, 3600, 3601, (c % 5000) as u32][(c / 2 % 5) as usize];
            let code_bytes = code.to_be_bytes();
            let with = message(0x0f, &[(1, &code_bytes), (2, &seconds.to_be_bytes())]);
            let without = message(0x0f, &[(1, &code_bytes)]);
            let made = Handshake::Refuse(Refuse {
                code: ProvisionError::from_wire_code(code).unwrap(),
                retry_after_seconds: Some(seconds),
            });
            let sound = limited && (1..=3600).contains(&seconds);
            Handshake::decode(&with).is_ok() == sound
                && made.encode(&mut [0; 32]).is_ok() == sound
                && Handshake::decode(&without).is_ok() != limited
        },
        on(|f| f.retry_unchecked = true),
    );
}

/// PC-7: a `Refuse` carries only its allow-list; an `Error` never a code of
/// the handshake.
#[test]
fn pc_7_each_message_carries_only_its_codes() {
    let property = |&c: &u64| {
        const REFUSABLE: [u16; 13] = [
            0x0101, 0x0102, 0x0103, 0x0104, 0x0105, 0x0106, 0x0107, 0x0108, 0x0301, 0x0302, 0x0305,
            0x0306, 0x0307,
        ];
        let code = [0x0100u16, 0x0200, 0x0300, 0x0400][(c % 4) as usize] + (c / 4 % 0x1a) as u16;
        let Ok(error) = ProvisionError::from_wire_code(code) else {
            return true;
        };
        let bytes = code.to_be_bytes();
        let retry = 5u32.to_be_bytes();
        let mut fields = vec![(1u8, &bytes[..])];
        if code == 0x0107 {
            fields.push((2, &retry));
        }
        let listed = REFUSABLE.contains(&code);
        let carried = ![0x0105, 0x0107, 0x0108].contains(&code);
        let refuse = Handshake::Refuse(Refuse {
            code: error,
            retry_after_seconds: (code == 0x0107).then_some(5),
        });
        let reply = Reply::Error(ErrorReply { code: error });
        Handshake::decode(&message(0x0f, &fields)).is_ok() == listed
            && refuse.encode(&mut [0; 32]).is_ok() == listed
            && Reply::decode(&message(0x3f, &[(1, &bytes)])).is_ok() == carried
            && reply.encode(&mut [0; 32]).is_ok() == carried
    };
    holds_and_kills(property, on(|f| f.any_code_in_refuse = true));
    holds_and_kills(property, on(|f| f.any_code_in_error = true));
}

/// PC-8: version and suite lists ascend strictly and never hold 0; nor is 0
/// ever the chosen version or suite. An unknown number is carried.
#[test]
fn pc_8_lists_ascend_and_hold_no_zero() {
    holds_and_kills(
        |&c| {
            let (a, b) = ((c % 4) as u16, (c / 4 % 4) as u16);
            let two = [a.to_be_bytes(), b.to_be_bytes()].concat();
            let list = U16List::from_be_bytes(&two).is_ok() == (0 < a && a < b);
            let unknown = U16List::from_be_bytes(&[0, 1, 0xff, 0xff]).is_ok();
            let version = a.to_be_bytes();
            let suite = b.to_be_bytes();
            let reply = message(
                0x02,
                &[
                    (1, &version),
                    (2, &suite),
                    (3, &[0; 8]),
                    (4, &[0; 16]),
                    (5, &[0; 16]),
                    (6, &[0; 4]),
                    (7, &[0, 1]),
                    (8, &[0, 1]),
                    (9, &[1]),
                ],
            );
            list && unknown && Handshake::decode(&reply).is_ok() == (a != 0 && b != 0)
        },
        on(|f| f.lists_unchecked = true),
    );
}

/// PC-9: an empty fragment changes nothing; a changed count discards the
/// partial message. Either way a retransmission then gets through.
#[test]
fn pc_9_empty_fragments_and_changed_counts_are_dropped() {
    let property = |&c: &u64| {
        let count = 2 + (c % 3) as u8;
        let mut whole = Reassembler::new();
        let first = whole.push(&[0x50, 0, 1, 0, count, 7], 0) == Ok(None);
        let empty = whole.push(&[0x50, 0, 1, 1, count], 0) == Err(CodecError::Malformed)
            && whole.push(&[0x50, 0, 2, 0, 1], 0) == Err(CodecError::Malformed)
            && whole.deadline().is_some();
        let changed = whole.push(&[0x50, 0, 1, 1, count + 1, 8], 0) == Err(CodecError::Malformed)
            && whole.deadline().is_none();
        let again = whole.push(&[0x50, 0, 1, 0, 1, 5], 0) == Ok(Some(&[5u8][..]));
        first && empty && changed && again
    };
    holds_and_kills(property, on(|f| f.keeps_empty_fragments = true));
    holds_and_kills(property, on(|f| f.accepts_a_changed_count = true));
}

/// PC-10: every broken passphrase rule is `Malformed`, however long the
/// passphrase; `TooLarge` is for a message over 2,048 bytes.
#[test]
fn pc_10_a_broken_passphrase_rule_is_malformed() {
    holds_and_kills(
        |&c| {
            let security = [
                Security::Open,
                Security::Wpa2Personal,
                Security::Wpa3Personal,
            ][(c % 3) as usize];
            // Printable and not hexadecimal.
            let passphrase = vec![b'z'; (c / 3 % 100) as usize];
            let request = Request::SetCredentials(SetCredentials {
                txn: &[0; 16],
                ssid: b"n",
                security,
                passphrase: &passphrase,
                hidden: false,
                required_checks: RequiredChecks::NONE,
            });
            let sound = match security {
                Security::Open => passphrase.is_empty(),
                _ => (8..=63).contains(&passphrase.len()),
            };
            match request.encode(&mut [0; 256]) {
                Ok(_) => sound,
                Err(e) => !sound && e == CodecError::Malformed,
            }
        },
        on(|f| f.long_passphrase_is_too_large = true),
    );
}

/// PC-11: `Timeout(Response)` is never sent nor read; the join stages and the
/// commit fail-safe are.
#[test]
fn pc_11_a_response_timeout_is_never_on_the_wire() {
    holds_and_kills(
        |&c| {
            use TimeoutStage as T;
            let stage = [
                T::Associate,
                T::KeyHandshake,
                T::Address,
                T::Gateway,
                T::Dns,
                T::Reachability,
                T::Response,
                T::Commit,
            ][(c % 8) as usize];
            let error = ProvisionError::Timeout(stage);
            let sent = stage != T::Response;
            let reply = Reply::Error(ErrorReply { code: error });
            error.wire_code() == sent.then_some(0x0410 + stage as u16)
                && reply.encode(&mut [0; 16]).is_ok() == sent
                && refused(&[0x3f, 1, 0, 2, 0x04, 0x17])
        },
        on(|f| f.sends_a_response_timeout = true),
    );
}

/// PC-12: a `Status` without any one of its seven fields is refused.
#[test]
fn pc_12_every_field_of_status_is_required() {
    holds_and_kills(
        |&c| {
            let fields = status_fields(2, 0, 0, 0, 0, 0);
            let omit = 1 + (c % 7) as u8;
            Reply::decode(&status_message(&fields, 0)).is_ok()
                && refused(&status_message(&fields, omit))
        },
        on(|f| f.status_fields_optional = true),
    );
}

/// PC-13: the table of section 20.7, checked over its whole input space.
#[test]
fn pc_13_status_fields_agree() {
    holds_and_kills(
        |&c| {
            let mut r = SplitMix64::new(c);
            let phase = 1 + below(&mut r, 6) as u8;
            let stage = [0, 0, 1, 6][below(&mut r, 4)];
            let error = [0u16, 0, 0x0302, 0x0401, 0x0418][below(&mut r, 5)];
            let confidence = below(&mut r, 3) as u8;
            let seconds = [0u16, 0, 1, 120, 121][below(&mut r, 5)];
            let sound = (confidence == 0) == (error == 0)
                && match phase {
                    1 => (error == 0 || error == 0x0302) && stage == 0 && seconds == 0,
                    2 | 5 => error == 0 && stage == 0 && seconds == 0,
                    3 => error == 0 && seconds == 0,
                    4 => error == 0 && stage == 0 && seconds <= 120,
                    _ => error != 0 && seconds == 0,
                };
            let fields = status_fields(phase, stage, error, 0, confidence, seconds);
            let made = Reply::Status(Status {
                txn: &[9; 16],
                phase: Phase::from_wire(phase).unwrap(),
                stage: (stage != 0).then(|| JoinStage::from_wire(stage).unwrap()),
                error: (error != 0).then(|| ProvisionError::from_wire_code(error).unwrap()),
                warnings: Warnings::default(),
                detail_confidence: DetailConfidence::from_wire(confidence).unwrap(),
                rollback_seconds: seconds,
            });
            Reply::decode(&status_message(&fields, 0)).is_ok() == sound
                && made.encode(&mut [0; 64]).is_ok() == sound
        },
        on(|f| f.accepts_inconsistent_status = true),
    );
}

/// PC-14: a scan page keeps its bounds, and the entries come out as put in.
#[test]
fn pc_14_scan_pages() {
    holds_and_kills(
        |&c| {
            let mut r = SplitMix64::new(c);
            let count = below(&mut r, 19);
            let name = vec![b'n'; [0, 1, 32, 33][below(&mut r, 4)]];
            let signal = r.next_u64() as u8 as i8;
            let entry = ScanEntry {
                ssid: &name,
                security: ScanSecurity::from_wire(below(&mut r, 4) as u8).unwrap(),
                signal_dbm: signal,
            };
            // Written by hand, so that a bad one can be written too.
            let group = body(&[
                (1, &name),
                (2, &[entry.security as u8]),
                (3, &[signal as u8]),
            ]);
            let one = [&(group.len() as u16).to_be_bytes()[..], &group].concat();
            let list = one.repeat(count);
            let mut out = [0u8; 64];
            let encoded = entry.encode(&mut out);
            let short_name = name.len() <= 32;
            let same = encoded.map(|n| out[..n] == one[..]) == Ok(true);
            let state = 1 + below(&mut r, 3) as u8;
            let pages = below(&mut r, 6) as u8;
            let input = message(0x32, &[(1, &[state]), (2, &[pages]), (3, &list)]);
            let listed = count == 0 || (short_name && count <= 16);
            let sound =
                listed && pages <= 4 && (state == 2 || pages == 0) && (pages != 0 || count == 0);
            let page_ok = match Reply::decode(&input) {
                Ok(Decoded {
                    value: Reply::ScanPage(page),
                    skipped: 0,
                }) => {
                    sound
                        && page.entries.len() == count
                        && page.entries.iter().count() == count
                        && page.entries.iter().all(|e| e == entry)
                }
                Ok(_) => false,
                Err(_) => !sound,
            };
            // The encoder refuses the same pages.
            let made = ScanEntries::from_bytes(&list).map(|entries| {
                Reply::ScanPage(ScanPage {
                    state: ScanState::from_wire(state).unwrap(),
                    page_count: pages,
                    entries,
                })
                .encode(&mut [0; 1024])
                .is_ok()
            });
            same == short_name && page_ok && made.unwrap_or(false) == sound
        },
        on(|f| f.accepts_bad_scan_pages = true),
    );
}
