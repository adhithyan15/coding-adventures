//! The numbered properties of USB00 (UC-P1..P5) and the device-ID ones of
//! USB03 (PC-P1, PC-P2), each with a mutant that must fail it, then
//! exhaustive single byte edits and fuzzing with budgets. UC-P6 and PC-P6, the
//! serial number, are in `serial.rs`. UC-P7 and UC-P8 belong to the host crate.
//!
//! A mutant is a wrong implementation written here, never a change to the
//! crate: a property that cannot tell it from the real one proves nothing.

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use command_stream::record::uint_at;
use usb_wire::descriptors::{BOS, CONFIGURATION, DEVICE, QUALIFIER, TOLERANT};
use usb_wire::*;

coding_adventures_test_bootstrap::install_counting_allocator!();

const SCALE: usize = if cfg!(debug_assertions) { 10 } else { 1 };

/// A test-side serializer, independent of the crate's tables: a configuration
/// with `interfaces` interfaces of `endpoints` endpoints each.
fn serialize(interfaces: u8, endpoints: u8, class_bytes: u8) -> Vec<u8> {
    let mut out = vec![9, 2, 0, 0, interfaces, 1, 0, 0x80, 1];
    for i in 0..interfaces {
        out.extend_from_slice(&[9, 4, i, 0, endpoints, 7, 1, 2, 0]);
        if class_bytes > 0 {
            out.extend_from_slice(&[2 + class_bytes, 0x24]);
            out.extend(std::iter::repeat_n(0xAA, usize::from(class_bytes)));
        }
        for e in 0..endpoints {
            out.extend_from_slice(&[7, 5, 0x80 | (e + 1), 2, 0x00, 0x02, i]);
        }
    }
    let total = (out.len() as u16).to_le_bytes();
    out[2..4].copy_from_slice(&total);
    out
}

fn gen(rng: &mut SplitMix64) -> Result<(u8, u8, u8), String> {
    Ok((
        (rng.next_u64() % 6) as u8,
        (rng.next_u64() % 8) as u8,
        (rng.next_u64() % 5) as u8,
    ))
}

const OPTIONS: PbtOptions = PbtOptions {
    num_tests: 500,
    max_retries: 10,
    max_shrink_steps: 0,
    is_ci: false,
};

/// Parses, checks the shape against what was serialized, and re-encodes.
fn round_trips(case: &(u8, u8, u8), alternate_offset: u8) -> bool {
    let (interfaces, endpoints, class) = *case;
    let bytes = serialize(interfaces, endpoints, class);
    let Ok(tree) = CONFIGURATION.parse(&bytes) else {
        return false;
    };
    let numbers: Vec<u64> = tree
        .expose()
        .iter()
        .filter(|n| n.tag == 4)
        .filter_map(|n| uint_at(&n.values, alternate_offset))
        .collect();
    numbers == (0..u64::from(interfaces)).collect::<Vec<_>>()
        && tree.expose().iter().filter(|n| n.tag == 5).count()
            == usize::from(interfaces * endpoints)
        && CONFIGURATION.encode(&tree).is_ok_and(|out| out == bytes)
}

/// UC-P1: parse(serialize(tree)) == tree.
#[test]
fn generated_configurations_round_trip() {
    let verdict = check_property(3, &OPTIONS, gen, |c| round_trips(c, 2), |c, _| (c, 0));
    assert_eq!(verdict, Verdict::Pass);
}

/// Negative control: reading the interface number from the neighbouring field
/// (the alternate setting) is caught.
#[test]
fn a_mutant_offset_is_caught() {
    let verdict = check_property(3, &OPTIONS, gen, |c| round_trips(c, 3), |c, _| (c, 0));
    assert!(matches!(verdict, Verdict::Fail { .. }));
}

/// UC-P2: every strict prefix of a valid configuration is refused.
fn refuses_prefixes(case: &(u8, u8, u8), accepts: fn(&[u8]) -> bool) -> bool {
    let bytes = serialize(case.0, case.1, case.2);
    accepts(&bytes) && (0..bytes.len()).all(|end| !accepts(&bytes[..end]))
}

#[test]
fn every_prefix_is_refused() {
    let real: fn(&[u8]) -> bool = |b| parse_configuration(b).is_ok();
    // Mutant: trusts `wTotalLength` in the header and looks no further.
    let trusting: fn(&[u8]) -> bool = |b| {
        b.first_chunk::<9>()
            .is_some_and(|header| configuration_total_length(header).is_ok())
    };
    let holds = |accepts| {
        check_property(
            5,
            &OPTIONS,
            gen,
            move |c| refuses_prefixes(c, accepts),
            |c, _| (c, 0),
        )
    };
    assert_eq!(holds(real), Verdict::Pass);
    assert!(matches!(holds(trusting), Verdict::Fail { .. }));
}

/// Unknown records behind a valid header: mostly two bytes or longer, so that
/// the walk has somewhere to go, and now and then a length of 0 or 1.
fn gen_records(rng: &mut SplitMix64) -> Result<Vec<u8>, String> {
    let mut out = vec![9, 2, 0, 0, 0, 1, 0, 0x80, 1];
    for _ in 0..2 + rng.next_u64() % 30 {
        let length = if rng.next_u64().is_multiple_of(40) {
            (rng.next_u64() % 2) as u8
        } else {
            2 + (rng.next_u64() % 4) as u8
        };
        out.extend_from_slice(&[length, 0x24]);
        out.extend(std::iter::repeat_n(
            0,
            usize::from(length.saturating_sub(2)),
        ));
    }
    let total = (out.len() as u16).to_le_bytes();
    out[2..4].copy_from_slice(&total);
    Ok(out)
}

/// The offsets a walk visited; `None` if it ran out of steps.
type Walk = fn(&[u8]) -> Option<Vec<u64>>;

/// UC-P3: a walk ends, and every step moves forward by a whole header. The
/// budget makes a walk that loops fail here rather than hang.
#[test]
fn parsing_ends_and_every_step_makes_progress() {
    let real: Walk = |b| {
        Some(parse_configuration(b).map_or_else(
            |_| Vec::new(),
            |tree| tree.expose().iter().map(|n| n.offset).collect(),
        ))
    };
    // Mutant: advances by the length byte and nothing else, so 0 never ends.
    let stuck: Walk = |b| {
        let (mut at, mut visited) = (0, Vec::new());
        while at < b.len() {
            if visited.len() > b.len() {
                return None;
            }
            visited.push(at as u64);
            at += usize::from(b[at]);
        }
        Some(visited)
    };
    // Mutant: creeps one byte at a time past a short length.
    let creeping: Walk = |b| {
        let (mut at, mut visited) = (0, Vec::new());
        while at < b.len() {
            visited.push(at as u64);
            at += usize::from(b[at]).max(1);
        }
        Some(visited)
    };
    let holds = |walk: Walk| {
        check_property(
            7,
            &OPTIONS,
            gen_records,
            move |b| {
                walk(b).is_some_and(|seen| {
                    seen.len() <= b.len() / 2 && seen.windows(2).all(|w| w[1] >= w[0] + 2)
                })
            },
            |v, _| (v, 0),
        )
    };
    assert_eq!(holds(real), Verdict::Pass);
    assert!(matches!(holds(stuck), Verdict::Fail { .. }));
    assert!(matches!(holds(creeping), Verdict::Fail { .. }));
    // Not vacuous: most cases parse, and into many records.
    let mut rng = SplitMix64::new(7);
    let walked = (0..500)
        .filter(|_| real(&gen_records(&mut rng).unwrap()).is_some_and(|w| w.len() > 3))
        .count();
    assert!(walked > 200, "{walked}");
}

/// UC-P4: `from_bytes(to_bytes(s)) == s`, against a layout written here.
#[test]
fn setup_packets_round_trip_little_endian() {
    let holds = |encode: fn(SetupPacket) -> [u8; 8]| {
        check_property(
            11,
            &OPTIONS,
            |rng: &mut SplitMix64| Ok::<u64, String>(rng.next_u64()),
            move |&n| {
                let packet = SetupPacket::from_bytes(n.to_le_bytes());
                encode(packet) == n.to_le_bytes()
                    && SetupPacket::parse(&encode(packet)) == Ok(packet)
            },
            |v, _| (v, 0),
        )
    };
    assert_eq!(holds(SetupPacket::to_bytes), Verdict::Pass);
    // Mutant: a big-endian `wValue`.
    let swapped = holds(|p| {
        let mut b = p.to_bytes();
        b.swap(2, 3);
        b
    });
    assert!(matches!(swapped, Verdict::Fail { .. }));
}

/// Interface descriptors, records, bytes, endpoints under one interface.
const LIMITS: [usize; 4] = [MAX_INTERFACES, 256, 4096, 30];

/// The same four quantities, counted by a walker written here.
fn counts(b: &[u8]) -> [usize; 4] {
    let (mut at, mut interfaces, mut records, mut endpoints, mut most) = (0, 0, 0, 0, 0);
    while at < b.len() {
        records += 1;
        match b[at + 1] {
            4 => {
                interfaces += 1;
                endpoints = 0;
            }
            5 => endpoints += 1,
            _ => {}
        }
        most = most.max(endpoints);
        at += usize::from(b[at]).max(2);
    }
    [interfaces, records, b.len(), most]
}

/// A configuration with `n` of quantity `kind`, and little of the others.
fn at_size(kind: usize, n: usize) -> Vec<u8> {
    let mut out = vec![9, 2, 0, 0, 0, 1, 0, 0x80, 1];
    match kind {
        0 => return serialize(n as u8, 0, 0),
        1 => out.extend([2, 0x24].repeat(n - 1)),
        2 => {
            while out.len() < n {
                let mut length = (n - out.len()).min(200);
                // Never leave a single byte over.
                if n - out.len() - length == 1 {
                    length -= 2;
                }
                out.extend_from_slice(&[length as u8, 0x24]);
                out.resize(out.len() + length - 2, 0);
            }
        }
        _ => {
            out[4] = 1;
            out.extend_from_slice(&[9, 4, 0, 0, n.min(30) as u8, 7, 1, 2, 0]);
            for e in 0..n {
                // The 15 numbers each way; past 30 an address has to repeat.
                let address = (e % 15) as u8 + 1 + if e / 15 % 2 == 1 { 0x80 } else { 0 };
                out.extend_from_slice(&[7, 5, address, 2, 64, 0, 0]);
            }
        }
    }
    let total = (out.len() as u16).to_le_bytes();
    out[2..4].copy_from_slice(&total);
    out
}

fn limits_hold(accepts: impl Fn(&[u8]) -> bool + std::panic::RefUnwindSafe) -> Verdict {
    check_property(
        13,
        &OPTIONS,
        |rng: &mut SplitMix64| {
            let kind = (rng.next_u64() % 4) as usize;
            Ok::<_, String>((kind, LIMITS[kind] - 2 + (rng.next_u64() % 5) as usize))
        },
        move |&(kind, n)| accepts(&at_size(kind, n)) == (n <= LIMITS[kind]),
        |v, _| (v, 0),
    )
}

/// UC-P5: nothing accepted exceeds a limit, and everything up to it is
/// accepted. Generated on both sides of each limit.
#[test]
fn no_accepted_configuration_exceeds_the_limits() {
    assert_eq!(
        limits_hold(|b| parse_configuration(b).is_ok()),
        Verdict::Pass
    );
    assert_eq!(
        limits_hold(|b| parse_configuration_tolerant(b).is_ok()),
        Verdict::Pass
    );
    // Mutants: each limit off by one, the others right.
    for wrong in 0..LIMITS.len() {
        let off_by_one = move |b: &[u8]| {
            let mut limits = LIMITS;
            limits[wrong] += 1;
            counts(b).iter().zip(limits).all(|(&got, max)| got <= max)
        };
        assert!(
            matches!(limits_hold(off_by_one), Verdict::Fail { .. }),
            "{wrong}"
        );
    }
}

/// Device-ID text from a few pieces, so that pairs, padding and junk all occur.
fn gen_id(rng: &mut SplitMix64) -> Result<Vec<u8>, String> {
    const PIECES: [&[u8]; 8] = [b"MFG", b"MDL", b":", b":", b";", b" ", b"x1", b"\xFF\x00"];
    Ok((0..rng.next_u64() % 40)
        .flat_map(|_| PIECES[(rng.next_u64() % 8) as usize].to_vec())
        .collect())
}

fn frame(declared: u16, text: &[u8]) -> Vec<u8> {
    [&declared.to_be_bytes()[..], text].concat()
}

/// PC-P1: a framed id parses to the same result as its text alone.
#[test]
fn framing_changes_nothing() {
    let holds = |parse: fn(&[u8]) -> Result<DeviceId, IdError>| {
        check_property(
            17,
            &OPTIONS,
            gen_id,
            move |text| {
                parse(&frame(text.len() as u16 + 2, text)) == parse_device_id_text(text, false)
            },
            |v, _| (v, 0),
        )
    };
    assert_eq!(holds(parse_device_id_response), Verdict::Pass);
    // Mutant: the length prefix stays in the first key.
    let kept = holds(|response| parse_device_id_text(response, false));
    assert!(matches!(kept, Verdict::Fail { .. }));
}

/// PC-P2: any response returns, within the limits, whatever length it claims.
#[test]
fn any_claimed_length_is_safe() {
    let holds = |parse: fn(&[u8]) -> Result<DeviceId, IdError>| {
        check_property(
            19,
            &OPTIONS,
            |rng: &mut SplitMix64| {
                let claimed = (rng.next_u64() % 200) as u16;
                gen_id(rng).map(|text| frame(claimed, &text))
            },
            move |response| {
                catch_unwind(AssertUnwindSafe(|| parse(response)))
                    .is_ok_and(|r| r.map_or(true, |id| id.pairs().len() <= 32))
            },
            |v, _| (v, 0),
        )
    };
    assert_eq!(holds(parse_device_id_response), Verdict::Pass);
    // Mutant: slices by the claimed length.
    let slicing = holds(|response| {
        let claimed = usize::from(u16::from_be_bytes([response[0], response[1]]));
        parse_device_id_text(&response[2..claimed], false)
    });
    assert!(matches!(slicing, Verdict::Fail { .. }));
}

#[test]
fn every_single_byte_edit_is_refused_or_round_trips() {
    let good = serialize(2, 2, 3);
    for at in 0..good.len() {
        for v in 0..=255 {
            let mut bytes = good.clone();
            bytes[at] = v;
            for schema in [CONFIGURATION, TOLERANT] {
                if let Ok(tree) = schema.parse(&bytes) {
                    assert_eq!(schema.encode(&tree).unwrap(), bytes, "{at} {v}");
                    // Strict acceptance implies the tolerant schema agrees.
                    assert_eq!(TOLERANT.parse(&bytes).unwrap(), tree);
                }
            }
        }
    }
}

#[test]
fn all_setup_fields_round_trip() {
    for v in 0..=u16::MAX {
        let [a, b] = v.to_le_bytes();
        let bytes = [a, b, b, a, a, a, b, b];
        assert_eq!(SetupPacket::from_bytes(bytes).to_bytes(), bytes);
        assert_eq!(
            SetupPacket::parse(&bytes),
            Ok(SetupPacket::from_bytes(bytes))
        );
    }
}

fn drive(name: &str, corpus: &[Vec<u8>], case: impl Fn(&[u8])) {
    let options = FuzzOptions {
        max_iterations: 100_000 / SCALE,
        seed: 0x05B,
        max_input_len: 4096,
        base_energy: 16,
    };
    let report = fuzz_target(corpus, &options, |input, coverage| {
        let (result, stats) = measure(|| catch_unwind(AssertUnwindSafe(|| case(input))));
        coverage.record_edge(input.len() % 512);
        match (result, stats) {
            (Err(_), _) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec![name.into()],
            },
            (_, Some(s)) if s.bytes_allocated > 1 << 20 => FuzzOutcome::Oom,
            _ => FuzzOutcome::Pass,
        }
    });
    assert!(
        report.iterations > 0 && report.is_clean(),
        "{name}: {:?}",
        report.crashes.first().map(|c| &c.minimal_input)
    );
}

#[test]
fn fuzz_trees() {
    let corpus = [
        serialize(2, 2, 3),
        serialize(1, 0, 0),
        vec![5, 15, 12, 0, 1, 7, 16, 2, 2, 0, 0, 0],
    ];
    drive("trees", &corpus, |input| {
        for schema in [CONFIGURATION, TOLERANT, BOS] {
            if let Ok(tree) = schema.parse(input) {
                assert!(tree.len() <= 256);
                assert_eq!(schema.encode(&tree).unwrap(), input);
            }
        }
        for tree in [
            parse_configuration(input),
            parse_configuration_tolerant(input),
            parse_other_speed(input),
        ]
        .into_iter()
        .flatten()
        {
            assert!(tree.expose().iter().filter(|n| n.tag == 4).count() <= MAX_INTERFACES);
        }
    });
}

#[test]
fn fuzz_records_strings_and_ids() {
    let corpus = [
        vec![
            0, 14, b'M', b'F', b'G', b':', b'a', b';', b'S', b'N', b':', b'1', b';',
        ],
        vec![6, 3, b'H', 0, b'i', 0],
        vec![18, 1, 0, 2, 0, 0, 0, 64, 1, 0, 2, 0, 0, 1, 1, 2, 3, 1],
        vec![10, 6, 0, 2, 0, 0, 0, 64, 1, 0],
    ];
    drive("records", &corpus, |input| {
        if let Ok(values) = DEVICE.parse_exact(input) {
            assert_eq!(DEVICE.encode(&values).unwrap(), input);
        }
        if let Ok(values) = QUALIFIER.parse_exact(input) {
            assert_eq!(QUALIFIER.encode(&values).unwrap(), input);
        }
        let _ = parse_string(input);
        for id in [
            parse_device_id_response(input),
            parse_device_id_text(input, false),
            parse_device_id_text(input, true),
        ]
        .into_iter()
        .flatten()
        {
            assert!(id.pairs().len() <= 32);
        }
        if let Some(header) = input.first_chunk::<9>() {
            assert!(configuration_total_length(header).map_or(true, |n| n <= 4096));
        }
        let _ = SetupPacket::parse(input);
    });
}
