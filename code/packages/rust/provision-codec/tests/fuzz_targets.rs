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
use coding_adventures_provision_codec::reply::Reply;
use coding_adventures_provision_codec::request::Request;
use coding_adventures_provision_codec::scan::ScanEntries;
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

/// A message built field by field with sizes and values near the right ones.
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
        (0x30, &[]),
        (0x31, &[6, 3, 4, 1]),
        (0x32, &[1, 1, 0]),
        (0x33, &[16, 1, 1, 2, 2, 1, 2]),
        (0x3f, &[2]),
    ][below(r, 22)];
    let mut m = vec![kind];
    for (tag, &size) in (1u8..).zip(sizes) {
        // Mostly the small numbers the registry assigns.
        let mut value: Vec<u8> = (0..size)
            .map(|_| match below(r, 8) {
                0 => r.next_u64() as u8,
                1..=3 => 1,
                _ => b'1',
            })
            .collect();
        let number = |r: &mut SplitMix64, n: u64| vec![below(r, n) as u8];
        match (kind, tag) {
            // Lists of versions and suites, ascending more often than not.
            (0x01, 1 | 2) | (0x02, 7 | 8) => {
                value = (1..=size as u16 / 2)
                    .flat_map(|i| (i + below(r, 2) as u16).to_be_bytes())
                    .collect();
            }
            (0x02, 1 | 2) => value = vec![0, below(r, 3) as u8],
            (0x02, 9) | (0x32, 1) => value = number(r, 5),
            (0x0f | 0x3f, 1) => value = vec![below(r, 5) as u8, below(r, 26) as u8],
            (0x0f, 2) => value = vec![0, 0, below(r, 2) as u8, r.next_u64() as u8],
            (0x24, 3 | 5) => value = number(r, 3),
            (0x24, 6) | (0x31, 4) => value = number(r, 9),
            (0x31, 3) => value = vec![0, 0, 0, below(r, 33) as u8],
            (0x32, 2) => value = number(r, 3),
            (0x32, 3) => {
                value.clear();
                for _ in 0..below(r, 3) {
                    let mut group = Vec::new();
                    field(&mut group, 1, &vec![b'n'; below(r, 4)]);
                    field(&mut group, 2, &number(r, 4));
                    field(&mut group, 3, &[r.next_u64() as u8]);
                    if below(r, 8) == 0 {
                        field(&mut group, 0x90, b"later");
                    }
                    value.extend((group.len() as u16).to_be_bytes());
                    value.extend(group);
                }
            }
            (0x33, 2) => value = number(r, 7),
            (0x33, 3) => value = number(r, 2),
            (0x33, 4) => value = vec![0, 0],
            (0x33, 5) => value = vec![0, below(r, 16) as u8],
            (0x33, 6) => value = number(r, 2),
            (0x33, 7) => value = vec![0, number(r, 2)[0]],
            _ => {}
        }
        field(&mut m, tag, &value);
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

#[test]
fn accepted_input_has_one_encoding() {
    let mut r = SplitMix64::new(0x23383);
    // Handshake, request, and each of the five replies; then entry lists.
    let mut accepted = [0u32; 8];
    for _ in 0..CASES {
        let m = input(&mut r);
        let mut out = [0u8; MAX_MESSAGE_LEN];
        if let Ok(d) = Handshake::decode(&m) {
            accepted[0] += 1;
            let n = d.value.encode(&mut out).expect("accepted");
            match d.skipped {
                0 => assert_eq!(out[..n], m[..]),
                _ => assert_eq!(Handshake::decode(&out[..n]).unwrap().value, d.value),
            }
        }
        if let Ok(d) = Request::decode(&m) {
            accepted[1] += 1;
            let n = d.value.encode(&mut out).expect("accepted");
            match d.skipped {
                0 => assert_eq!(out[..n], m[..]),
                // Skipped fields change the padding, never the value.
                _ => assert_eq!(Request::decode(&out[..n]).unwrap().value, d.value),
            }
        }
        if let Ok(d) = Reply::decode(&m) {
            accepted[match d.value {
                Reply::Ok => 2,
                Reply::Info(_) => 3,
                Reply::ScanPage(_) => 4,
                Reply::Status(_) => 5,
                Reply::Error(_) => 6,
            }] += 1;
            let n = d.value.encode(&mut out).expect("accepted");
            match d.skipped {
                0 => assert_eq!(out[..n], m[..]),
                _ => assert_eq!(Reply::decode(&out[..n]).unwrap().value, d.value),
            }
        }
        // The list of a page, on its own: after its twelve bytes of headers.
        let list = m.get(12..).unwrap_or_default();
        if let Ok(entries) = ScanEntries::from_bytes(list) {
            assert_eq!(entries.iter().count(), entries.len());
            accepted[7] += u32::from(!entries.is_empty());
            if entries.skipped() == 0 {
                let n: usize = entries
                    .iter()
                    .fold(0, |n, e| n + e.encode(&mut out[n..]).expect("accepted"));
                assert_eq!(out[..n], *list);
            }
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
/// never panics, and an undamaged run that starts with nothing held gives out
/// only the message that was sent.
///
/// The limit: fragments carry no authentication. A damaged one can leave a
/// partial message with the `msg_seq` and `count` of a later real message, and
/// its bytes then join the real parts into something nobody sent. The
/// reassembler cannot tell; the AEAD refuses the result. So each undamaged run
/// here begins after `clear`.
#[test]
fn reassembly_under_loss_reordering_and_damage() {
    // The default seed, and two that gave out a joined message before `clear`.
    for seed in [0x5_1000, 65, 290] {
        reassembly_run(seed);
    }
}

fn reassembly_run(seed: u64) {
    let mut r = SplitMix64::new(seed);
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
        if !damaged {
            whole.clear();
        }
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
                        assert_eq!(got, message, "seed {seed}, message {seq}");
                    }
                }
            }
        }
    }
    assert!(sent_datagrams >= 10_000, "seed {seed}: {sent_datagrams}");
    assert!(delivered >= 1_500, "seed {seed}: {delivered}");
}
