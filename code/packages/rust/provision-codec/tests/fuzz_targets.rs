//! Bounded, seeded, black-box fuzzing (no coverage instrumentation).
//!
//! Inputs are random bytes, and valid messages with a few random changes, so
//! that both the refusing and the accepting paths are reached. For every
//! accepted input:
//!
//! - if no optional field was skipped, encoding the value gives the input back;
//! - otherwise the encoding of the value decodes to the same value.

use coding_adventures_provision_codec::fragment::{split, Fragment, Reassembler};
use coding_adventures_provision_codec::handshake::Handshake;
use coding_adventures_provision_codec::reply::{decode_ok_body, ErrorReply, Info, Status};
use coding_adventures_provision_codec::request::Request;
use coding_adventures_provision_codec::sealed::Sealed;
use coding_adventures_provision_codec::MAX_MESSAGE_LEN;
use coding_adventures_test_bootstrap::prng::SplitMix64;

const CASES: u32 = 100_000;

fn below(r: &mut SplitMix64, n: u64) -> usize {
    (r.next_u64() % n) as usize
}

fn field(m: &mut Vec<u8>, tag: u8, value: &[u8]) {
    m.push(tag);
    m.extend((value.len() as u16).to_be_bytes());
    m.extend(value);
}

/// A message built field by field with sizes near the right ones.
fn plausible(r: &mut SplitMix64) -> Vec<u8> {
    let (kind, sizes): (u8, &[usize]) = [
        (0x01, &[2, 4, 16][..]),
        (0x02, &[2, 2, 8, 16, 16, 4, 2, 2, 1]),
        (0x03, &[65]),
        (0x04, &[65, 32]),
        (0x05, &[32]),
        (0x0f, &[2, 4]),
        (0x0f, &[2]),
        (0x20, &[]),
        (0x21, &[1]),
        (0x22, &[]),
        (0x23, &[1]),
        (0x24, &[16, 5, 1, 9, 1, 1]),
        (0x25, &[16]),
        (0x26, &[16]),
        (0x27, &[16]),
        (0x28, &[16]),
        (0x29, &[]),
        (0x3f, &[2]),
        // Bodies of Info and Status, after a stand-in type byte.
        (0x00, &[6, 3, 4, 1]),
        (0x00, &[16, 1, 1, 2, 2, 1, 2]),
    ][below(r, 20)];
    let mut m = vec![kind];
    for (tag, &size) in (1u8..).zip(sizes) {
        let value: Vec<u8> = (0..size)
            .map(|_| match below(r, 8) {
                0 => r.next_u64() as u8,
                1..=3 => 1,
                _ => b'1',
            })
            .collect();
        // Security is one of three values.
        match kind == 0x24 && tag == 3 {
            true => field(&mut m, tag, &[below(r, 3) as u8]),
            false if kind == 0x24 && tag == 5 => field(&mut m, tag, &[below(r, 2) as u8]),
            false => field(&mut m, tag, &value),
        }
    }
    if kind == 0x24 {
        let padding = vec![0; 192 - m.len() - 3];
        field(&mut m, 0x80, &padding);
    }
    if below(r, 6) == 0 && kind != 0x24 {
        field(&mut m, 0x90 + below(r, 8) as u8, b"later");
    }
    m
}

fn mutate(r: &mut SplitMix64, mut m: Vec<u8>) -> Vec<u8> {
    for _ in 0..[0, 0, 1, 1, 2, 4][below(r, 6)] {
        let at = below(r, m.len() as u64 + 1);
        match below(r, 4) {
            0 if at < m.len() => m[at] ^= 1 << below(r, 8),
            1 if at < m.len() => {
                m.remove(at);
            }
            2 => m.truncate(at),
            _ => m.insert(at, r.next_u64() as u8),
        }
    }
    m
}

fn input(r: &mut SplitMix64) -> Vec<u8> {
    match below(r, 5) {
        0 => {
            let len = below(r, 300);
            (0..len).map(|_| r.next_u64() as u8).collect()
        }
        _ => {
            let m = plausible(r);
            mutate(r, m)
        }
    }
}

/// Check one accepted value against its input.
fn same<T: PartialEq + std::fmt::Debug>(
    input: &[u8],
    value: T,
    skipped: u8,
    encode: impl Fn(&T, &mut [u8]) -> usize,
    decode: impl Fn(&[u8]) -> T,
) {
    let mut out = [0u8; MAX_MESSAGE_LEN];
    let n = encode(&value, &mut out);
    match skipped {
        0 => assert_eq!(&out[..n], input),
        _ => assert_eq!(decode(&out[..n]), value),
    }
}

#[test]
fn accepted_input_has_one_encoding() {
    let mut r = SplitMix64::new(0x23383);
    let mut accepted = [0u32; 6];
    for _ in 0..CASES {
        let m = input(&mut r);
        if let Ok(d) = Handshake::decode(&m) {
            accepted[0] += 1;
            // Borrowed values are compared through their bytes.
            let mut out = [0u8; MAX_MESSAGE_LEN];
            let n = d.value.encode(&mut out).expect("accepted");
            match d.skipped {
                0 => assert_eq!(out[..n], m[..]),
                _ => assert_eq!(Handshake::decode(&out[..n]).unwrap().value, d.value),
            }
        }
        if let Ok(d) = Request::decode(&m) {
            accepted[1] += 1;
            let mut out = [0u8; MAX_MESSAGE_LEN];
            let n = d.value.encode(&mut out).expect("accepted");
            match d.skipped {
                0 => assert_eq!(out[..n], m[..]),
                // Skipped fields change the padding, never the value.
                _ => assert_eq!(Request::decode(&out[..n]).unwrap().value, d.value),
            }
        }
        if let Ok(d) = ErrorReply::decode(&m) {
            accepted[2] += 1;
            same(
                &m,
                d.value,
                d.skipped,
                |v, o| v.encode(o).unwrap(),
                |b| ErrorReply::decode(b).unwrap().value,
            );
        }
        let body = m.get(1..).unwrap_or_default();
        if let Ok(d) = Info::decode_body(body) {
            accepted[3] += 1;
            let mut out = [0u8; MAX_MESSAGE_LEN];
            let n = d.value.encode_body(&mut out).expect("accepted");
            match d.skipped {
                0 => assert_eq!(out[..n], body[..]),
                _ => assert_eq!(Info::decode_body(&out[..n]).unwrap().value, d.value),
            }
        }
        if let Ok(d) = Status::decode_body(body) {
            accepted[4] += 1;
            let mut out = [0u8; MAX_MESSAGE_LEN];
            let n = d.value.encode_body(&mut out).expect("accepted");
            match d.skipped {
                0 => assert_eq!(out[..n], body[..]),
                _ => assert_eq!(Status::decode_body(&out[..n]).unwrap().value, d.value),
            }
        }
        if decode_ok_body(body).is_ok() {
            accepted[5] += 1;
        }
    }
    assert!(accepted.iter().all(|&n| n >= 100), "{accepted:?}");
}

#[test]
fn envelopes_and_fragments_have_one_encoding() {
    let mut r = SplitMix64::new(0x10_50);
    let mut accepted = [0u32; 2];
    for _ in 0..CASES {
        let len = below(&mut r, 60);
        let mut m: Vec<u8> = (0..len).map(|_| r.next_u64() as u8).collect();
        if len > 5 && below(&mut r, 2) == 0 {
            m[0] = [0x10, 0x50][below(&mut r, 2)];
            m[3] %= 4;
            m[4] %= 4;
        }
        let mut out = [0u8; 128];
        if let Ok(sealed) = Sealed::decode(&m) {
            accepted[0] += 1;
            let n = sealed.encode(&mut out).expect("accepted");
            assert_eq!(out[..n], m[..]);
        }
        if let Ok(fragment) = Fragment::decode(&m) {
            accepted[1] += 1;
            let n = fragment.encode(&mut out).expect("accepted");
            assert_eq!(out[..n], m[..]);
        }
    }
    assert!(accepted.iter().all(|&n| n >= 1_000), "{accepted:?}");
}

/// Messages cut up, shuffled, repeated, damaged and mixed: the reassembler
/// never panics, and whatever it gives out for an undamaged run is the
/// message that was sent.
#[test]
fn reassembly_under_loss_reordering_and_damage() {
    let mut r = SplitMix64::new(0x5_1000);
    let mut whole = Reassembler::new();
    let (mut now, mut delivered, mut sent_datagrams) = (0u64, 0u32, 0u32);
    for seq in 0..8_000u16 {
        let len = 1 + below(&mut r, if seq % 50 == 0 { 2048 } else { 100 });
        let message: Vec<u8> = (0..len).map(|_| r.next_u64() as u8).collect();
        let size = 20 + below(&mut r, 200);
        let mut parts: Vec<Vec<u8>> = split(&message, seq, size)
            .expect("fits")
            .map(|f| {
                let mut out = [0u8; 256];
                let n = f.encode(&mut out).expect("fits");
                out[..n].to_vec()
            })
            .collect();
        for i in (1..parts.len()).rev() {
            parts.swap(i, below(&mut r, i as u64 + 1));
        }
        let damaged = below(&mut r, 3) == 0;
        for part in parts {
            sent_datagrams += 1;
            let part = match damaged {
                true => mutate(&mut r, part),
                false => part,
            };
            now += [0, 1, 1, 6_000][below(&mut r, if damaged { 4 } else { 3 })];
            let copies = 1 + usize::from(below(&mut r, 10) == 0);
            for _ in 0..copies {
                if let Ok(Some(got)) = whole.push(&part, now) {
                    delivered += 1;
                    if !damaged {
                        assert_eq!(got, message, "message {seq}");
                    }
                }
            }
        }
    }
    assert!(sent_datagrams >= 10_000, "{sent_datagrams}");
    assert!(delivered >= 1_500, "{delivered}");
}
