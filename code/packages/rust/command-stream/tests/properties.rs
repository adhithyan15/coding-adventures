//! E3: claims over generated inputs, each with the mutant it rejects. The
//! names CS-P1 to CS-P5 are the rows of PRN26's property table.

mod common;

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::pbt::{check_property, shrink_bytes, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use command_stream::record::{Check, Endian, Field, Record, Value};
use command_stream::stream::{Command, Limits, Mode, Payload, StreamParser, Table};
use command_stream::{Error, ErrorKind};
use common::*;

coding_adventures_test_bootstrap::install_counting_allocator!();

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

// ---- CS-P3: a declared length above its bound fails before buffering ----
//
// The generated case is a command whose header declares more payload than the
// limits allow, followed by some of that payload, delivered in chunks:
//
//   | header (declares N > room) | payload bytes that must never be kept ... |
//                              ^
//                 the parser must refuse here, on the push that brings the
//                 last header byte, never holding more than the header

struct Oversized {
    limits: Limits,
    header: Vec<u8>,
    declared: u64,
    room: usize,
    extra: usize,
    chunk: usize,
}

/// Turns arbitrary bytes into a case, so that the byte shrinker applies.
fn oversized(input: &[u8]) -> Oversized {
    let b = |i: usize| input.get(i).copied().unwrap_or(0);
    let which = b(0) % 3;
    let header_len: usize = if which == 0 { 2 } else { 5 };
    let max_payload_bytes = usize::from(b(1) % 201);
    let max_command_bytes = header_len + usize::from(b(2));
    let room = max_payload_bytes.min(max_command_bytes - header_len);
    let (header, declared) = match which {
        // LINE: a one-byte length.
        0 => {
            let n = room + 1 + usize::from(b(3)) % (255 - room);
            (vec![b'L', n as u8], n as u64)
        }
        // BIG: a four-byte length, up to u32::MAX.
        1 => {
            let n = (room as u32 + 1).saturating_add(u32::from_le_bytes([b(3), b(4), b(5), b(6)]));
            ([&b"B"[..], &n.to_le_bytes()].concat(), u64::from(n))
        }
        // IMAGE: a product of two two-byte fields, sometimes 65535 squared.
        _ => {
            let (w, h) = if b(5) % 8 == 0 {
                (u16::MAX, u16::MAX)
            } else {
                let w = u16::from(b(3).max(1));
                (w, room as u16 / w + 1 + u16::from(b(4)))
            };
            (
                [&b"I"[..], &w.to_le_bytes(), &h.to_le_bytes()].concat(),
                u64::from(w) * u64::from(h),
            )
        }
    };
    Oversized {
        limits: Limits {
            max_command_bytes,
            max_payload_bytes,
            ..LIMITS
        },
        header,
        declared,
        room,
        extra: if b(7) % 4 == 0 {
            64 * 1024
        } else {
            usize::from(b(7))
        },
        chunk: match b(8) % 9 {
            0 => usize::MAX,
            n => usize::from(n),
        },
    }
}

/// What a run over an oversized case looked like from outside.
struct Observed {
    error: Option<ErrorKind>,
    /// Bytes handed over before, and including, the push that failed.
    before: usize,
    after: usize,
    max_held: usize,
    events: usize,
    allocated: u64,
}

fn refused_from_the_header(case: &Oversized, seen: &Observed) -> bool {
    let header = case.header.len();
    seen.error
        == Some(ErrorKind::LengthTooLarge {
            declared: case.declared,
            max: case.room as u64,
        })
        && seen.before < header
        && seen.after >= header
        && seen.max_held <= header
        && seen.events == 0
        && seen.allocated < 1024
}

fn observe_parser(case: &Oversized) -> Observed {
    // Built before measuring: only what the parser allocates is counted.
    let mut wire = case.header.clone();
    wire.resize(case.header.len() + case.extra, 0x55);
    let (mut seen, stats) = measure(|| {
        let mut parser = StreamParser::new(&TOY, Mode::Strict, case.limits);
        let mut events = 0;
        let (mut after, mut max_held) = (0, 0);
        for chunk in wire.chunks(case.chunk.min(wire.len())) {
            let before = after;
            after += chunk.len();
            let result = parser.push::<Error>(chunk, &mut |_| {
                events += 1;
                Ok(())
            });
            max_held = max_held.max(parser.buffered());
            if let Err(e) = result {
                return Observed {
                    error: Some(e.kind),
                    before,
                    after,
                    max_held,
                    events,
                    allocated: 0,
                };
            }
        }
        Observed {
            error: None,
            before: after,
            after,
            max_held,
            events,
            allocated: 0,
        }
    });
    // No allocator statistics is a failure, not a free pass.
    seen.allocated = stats.map_or(u64::MAX, |s| s.bytes_allocated);
    seen
}

/// The CS-P3 mutant: it keeps the payload as it arrives and only judges the
/// length once it holds everything it is going to get.
fn observe_check_after_buffering(case: &Oversized) -> Observed {
    let mut wire = case.header.clone();
    wire.resize(case.header.len() + case.extra, 0x55);
    let mut held = Vec::new();
    let (mut before, mut after) = (0, 0);
    for chunk in wire.chunks(case.chunk.min(wire.len())) {
        before = after;
        after += chunk.len();
        held.extend_from_slice(chunk);
    }
    Observed {
        error: Some(ErrorKind::LengthTooLarge {
            declared: case.declared,
            max: case.room as u64,
        }),
        before,
        after,
        max_held: held.len(),
        events: 0,
        allocated: held.capacity() as u64,
    }
}

fn gen_bytes(rng: &mut SplitMix64) -> Result<Vec<u8>, String> {
    Ok((0..24).map(|_| rng.next_u64() as u8).collect())
}

fn holds_for_bytes(
    seed: u64,
    prop: impl Fn(&Vec<u8>) -> bool + std::panic::RefUnwindSafe,
) -> Verdict {
    let options = PbtOptions {
        num_tests: 600,
        ..options()
    };
    check_property(seed, &options, gen_bytes, prop, |x, p| {
        shrink_bytes(&x, |c| p(&c.to_vec()), 200)
    })
}

/// CS-P3.
#[test]
fn a_length_above_its_bound_is_refused_before_buffering() {
    let verdict = holds_for_bytes(3, |input| {
        let case = oversized(input);
        refused_from_the_header(&case, &observe_parser(&case))
    });
    assert_eq!(verdict, Verdict::Pass);
}

#[test]
fn a_mutant_that_checks_after_buffering_is_caught() {
    let verdict = holds_for_bytes(3, |input| {
        let case = oversized(input);
        refused_from_the_header(&case, &observe_check_after_buffering(&case))
    });
    assert!(matches!(verdict, Verdict::Fail { .. }));
}

// ---- CS-P5: the longest prefix wins ----
//
// Random tables over the alphabet {a, b, c}, so that prefixes nest often
// ("a", "ab", "abca"), in random row order, read over random input. The
// parser is compared with a model that is too simple to be wrong: at each
// position, look at every row and take the longest one that matches.

const EMPTY: Record = Record {
    name: "empty",
    fields: &[],
    rules: &[],
};

struct PrefixCase {
    prefixes: Vec<Vec<u8>>,
    input: Vec<u8>,
    chunk: usize,
}

fn prefix_case(bytes: &[u8]) -> PrefixCase {
    let mut source = bytes.iter().copied();
    let mut next = move || source.next().unwrap_or(0);
    let chunk = 1 + usize::from(next() % 5);
    let rows = 2 + next() % 5;
    let mut prefixes: Vec<Vec<u8>> = Vec::new();
    for _ in 0..rows {
        let len = 1 + next() % 3;
        let prefix: Vec<u8> = (0..len).map(|_| b'a' + next() % 3).collect();
        if !prefixes.contains(&prefix) {
            prefixes.push(prefix);
        }
    }
    let input = (0..next() % 32).map(|_| b'a' + next() % 3).collect();
    PrefixCase {
        prefixes,
        input,
        chunk,
    }
}

type Reading = (Vec<u16>, Option<ErrorKind>);

/// The model. `pick` chooses among the rows that match here.
fn model(case: &PrefixCase, pick: fn(&[Vec<u8>], &[u8]) -> Option<usize>) -> Reading {
    let mut ids = Vec::new();
    let mut rest = &case.input[..];
    while !rest.is_empty() {
        match pick(&case.prefixes, rest) {
            Some(row) => {
                ids.push(row as u16);
                rest = &rest[case.prefixes[row].len()..];
            }
            None => {
                let partial = case.prefixes.iter().any(|p| p.starts_with(rest));
                let kind = if partial {
                    ErrorKind::Truncated
                } else {
                    ErrorKind::UnknownCommand
                };
                return (ids, Some(kind));
            }
        }
    }
    (ids, None)
}

fn longest(prefixes: &[Vec<u8>], rest: &[u8]) -> Option<usize> {
    (0..prefixes.len())
        .filter(|&i| rest.starts_with(&prefixes[i]))
        .max_by_key(|&i| prefixes[i].len())
}

/// The CS-P5 mutant: the first row that matches, however short.
fn first_row(prefixes: &[Vec<u8>], rest: &[u8]) -> Option<usize> {
    prefixes.iter().position(|p| rest.starts_with(p))
}

/// Runs the real parser over the case. Tables must be `'static`, so each case
/// leaks its own small one; the test process is short lived.
fn parsed(case: &PrefixCase) -> Reading {
    let commands: Vec<Command> = case
        .prefixes
        .iter()
        .enumerate()
        .map(|(i, prefix)| Command {
            id: i as u16,
            name: "row",
            prefix: Box::leak(prefix.clone().into_boxed_slice()),
            fields: &EMPTY,
            payload: Payload::None,
        })
        .collect();
    let table: &'static Table = Box::leak(Box::new(Table {
        commands: Box::leak(commands.into_boxed_slice()),
    }));
    assert!(table.check());
    let (events, result) = run(table, Mode::Strict, LIMITS, &case.input, &[case.chunk]);
    (
        events.iter().filter_map(|e| e.2).collect(),
        result.err().map(|e| e.kind),
    )
}

/// CS-P5.
#[test]
fn the_longest_prefix_wins() {
    let verdict = holds_for_bytes(5, |bytes| {
        let case = prefix_case(bytes);
        parsed(&case) == model(&case, longest)
    });
    assert_eq!(verdict, Verdict::Pass);
}

#[test]
fn a_first_row_wins_mutant_is_caught() {
    let verdict = holds_for_bytes(5, |bytes| {
        let case = prefix_case(bytes);
        parsed(&case) == model(&case, first_row)
    });
    assert!(matches!(verdict, Verdict::Fail { .. }));
}
