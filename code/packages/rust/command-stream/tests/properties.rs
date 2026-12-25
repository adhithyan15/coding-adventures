//! E3: claims over generated inputs, each with the mutant it rejects.

mod common;

use coding_adventures_test_bootstrap::pbt::{check_property, shrink_bytes, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use command_stream::record::{Check, Endian, Field, Record, Value};
use command_stream::stream::Mode;
use command_stream::Error;
use common::*;

/// Bytes that are mostly toy commands, sometimes damaged.
fn gen_job(rng: &mut SplitMix64) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for _ in 0..rng.next_u64() % 8 {
        let n = (rng.next_u64() % 5) as u8;
        match rng.next_u64() % 9 {
            0 => out.extend(std::iter::repeat_n(0, usize::from(n) + 1)),
            1 => out.extend_from_slice(&[b'H', 0, n]),
            2 => {
                out.extend_from_slice(&[b'L', n]);
                out.extend((0..n).map(|_| rng.next_u64() as u8));
            }
            3 => out.push(b'E'),
            4 => out.extend_from_slice(b"Tab;"),
            5 => out.extend_from_slice(&[b'I', n, 0, 1, 0]),
            6 => out.extend_from_slice(b"\x1bAB"),
            7 => out.extend_from_slice(&[0x1b, n]),
            _ => out.push(rng.next_u64() as u8),
        }
    }
    Ok(out)
}

fn options() -> PbtOptions {
    PbtOptions {
        num_tests: 3000,
        max_retries: 10,
        max_shrink_steps: 200,
        is_ci: false,
    }
}

fn holds(seed: u64, prop: impl Fn(&Vec<u8>) -> bool + std::panic::RefUnwindSafe) -> Verdict {
    check_property(seed, &options(), gen_job, prop, |x, p| {
        shrink_bytes(&x, |c| p(&c.to_vec()), 200)
    })
}

/// CS-P1, CS-P2, CS-P4: chunking never changes events or errors.
#[test]
fn any_chunking_gives_the_same_events() {
    let verdict = holds(1, |input| {
        [Mode::Strict, Mode::Lenient].iter().all(|&mode| {
            let whole = run(&TOY, mode, LIMITS, input, &[usize::MAX]);
            [&[1][..], &[2], &[3, 1, 7]]
                .iter()
                .all(|chunks| run(&TOY, mode, LIMITS, input, chunks) == whole)
        })
    });
    assert_eq!(verdict, Verdict::Pass);
    // Exhaustively: every split point of one job with every payload kind.
    let job = b"\0\0H\x00\x01L\x03abcTxy;I\x01\x00\x02\x00pq\x1bAB\x1b\x02E";
    let whole = run(&TOY, Mode::Strict, LIMITS, job, &[usize::MAX]);
    for split in 1..job.len() {
        assert_eq!(
            run(&TOY, Mode::Strict, LIMITS, job, &[split, usize::MAX]),
            whole
        );
    }
}

fn reencode(input: &[u8]) -> Option<Vec<u8>> {
    use command_stream::stream::{Event, StreamParser};
    let mut out = Vec::new();
    let mut parser = StreamParser::new(&TOY, Mode::Strict, LIMITS);
    parser
        .parse_all::<Error>(input, &mut |e| match e {
            Event::Command(n) => TOY.encode(n.id, &n.values, n.payload, &LIMITS, &mut out),
            Event::Opaque { .. } => unreachable!("strict mode"),
        })
        .ok()?;
    Some(out)
}

/// Round trip: whatever strict mode accepts re-encodes to the same bytes, so
/// no two byte strings mean the same thing (parser differential).
#[test]
fn accepted_input_re_encodes_identically_and_lenient_agrees() {
    let verdict = holds(2, |input| match reencode(input) {
        None => true,
        Some(out) => {
            out == *input
                && run(&TOY, Mode::Strict, LIMITS, input, &[5]).0
                    == run(&TOY, Mode::Lenient, LIMITS, input, &[5]).0
        }
    });
    assert_eq!(verdict, Verdict::Pass);
}

/// Negative control: the harness does find a broken round trip. The mutant
/// writer drops the last byte.
#[test]
fn a_mutant_writer_is_caught() {
    let verdict = holds(2, |input| match reencode(input) {
        Some(mut out) => {
            out.pop();
            out == *input
        }
        None => true,
    });
    assert!(matches!(verdict, Verdict::Fail { .. }));
}

/// And a chunking-dependent mutant: one that only looks at the first chunk.
#[test]
fn a_mutant_that_assumes_whole_commands_is_caught() {
    let verdict = holds(1, |input| {
        let first = &input[..input.len().min(3)];
        run(&TOY, Mode::Strict, LIMITS, first, &[3]) == run(&TOY, Mode::Strict, LIMITS, input, &[3])
    });
    assert!(matches!(verdict, Verdict::Fail { .. }));
}

/// Exhaustive over small domains: every 16-bit value through both byte orders,
/// and every byte against every kind of check.
#[test]
fn integers_and_checks_exhaustively() {
    const BOTH: Record = Record {
        name: "both",
        fields: &[
            Field::uint("le", 2, Endian::Little, Check::Any),
            Field::uint("be", 2, Endian::Big, Check::Any),
        ],
        rules: &[],
    };
    for v in 0..=u16::MAX {
        let bytes = [v.to_le_bytes(), v.to_be_bytes()].concat();
        let values = BOTH.parse_exact(&bytes).unwrap();
        assert_eq!(values, [Value::Uint(v.into()), Value::Uint(v.into())]);
        assert_eq!(BOTH.encode(&values).unwrap(), bytes);
    }
    macro_rules! domain {
        ($check:expr, $model:expr) => {{
            const R: Record = Record {
                name: "r",
                fields: &[Field::u8("v", $check)],
                rules: &[],
            };
            let model: fn(u8) -> bool = $model;
            for b in 0..=255u8 {
                assert_eq!(R.parse_exact(&[b]).is_ok(), model(b), "{b}");
            }
        }};
    }
    domain!(Check::Any, |_| true);
    domain!(Check::Range(3, 9), |b| (3..=9).contains(&b));
    domain!(Check::OneOf(&[1, 200]), |b| b == 1 || b == 200);
    domain!(
        Check::Bits {
            defined: 0x8F,
            nonzero: 0x0F
        },
        |b| b & 0x70 == 0 && b & 0x0F != 0
    );
    domain!(Check::Zero, |b| b == 0);
    domain!(Check::Enum(KIND_NAMES), |b| b == 1 || b == 2);
    domain!(Check::Named(KIND_NAMES), |_| true);
}

/// Every single-byte change of a valid record or tree parses to something that
/// re-encodes to exactly the changed bytes, or is refused.
#[test]
fn single_byte_edits_never_alias() {
    let values = mixed_values(&[b"ab"], b"zz");
    let good = MIXED.encode(&values).unwrap();
    for i in 0..good.len() {
        for v in 0..=255u8 {
            let mut bytes = good.clone();
            bytes[i] = v;
            if let Ok(parsed) = MIXED.parse_exact(&bytes) {
                assert_eq!(MIXED.encode(&parsed).unwrap(), bytes);
            }
        }
    }
    for i in 0..TREE_BYTES.len() {
        for v in 0..=255u8 {
            let mut bytes = TREE_BYTES.to_vec();
            bytes[i] = v;
            if let Ok(nodes) = TREE.parse(&bytes) {
                assert_eq!(TREE.encode(&nodes).unwrap(), bytes, "{i} {v}");
            }
        }
    }
}
