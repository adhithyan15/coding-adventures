//! LG-P3/P4: every well-formed job passes; single edits that change a checked
//! quantity do not; chunking never matters. With a mutant that must fail.

mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};

use brother_ql_lang::table::LIMITS;
use brother_ql_lang::{parse_status, QlValidator, TABLE};
use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::verdict::Verdict;
use command_stream::stream::{Event, Mode, StreamParser};
use command_stream::validate::JobValidator;
use common::*;

coding_adventures_test_bootstrap::install_counting_allocator!();

const SCALE: usize = if cfg!(debug_assertions) { 10 } else { 1 };

fn options(n: usize) -> PbtOptions {
    PbtOptions {
        num_tests: n,
        max_retries: 10,
        max_shrink_steps: 0,
        is_ci: false,
    }
}

#[test]
fn well_formed_jobs_pass_in_any_chunking() {
    let verdict = check_property(
        11,
        &options(30),
        |rng| {
            Ok((
                1 + (rng.next_u64() % 3) as u32,
                150 + (rng.next_u64() % 40) as u32,
                1 + (rng.next_u64() % 700) as usize,
            ))
        },
        |&(pages, lines, chunk)| {
            let expect = brother_ql_lang::Expectations { pages, ..HARDWARE };
            validate(expect, &job(pages, lines), chunk)
                .is_ok_and(|s| s.pages == pages && s.raster_lines == u64::from(pages * lines))
        },
        |case, _| (case, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

/// Every one-byte change to the header and footer is refused, except in the
/// fields that are free to vary. This pins down which those are.
#[test]
fn single_byte_edits_of_the_job_frame() {
    let good = job(1, 150);
    let free = [
        AT_INFO + 3,     // valid flags
        AT_EXPANDED + 3, // cut at end, two colour, 600 dpi
        AT_VARIOUS + 3,  // auto cut
        AT_EVERY + 3,    // cut every n
        AT_MARGIN + 3,   // margin low byte
        AT_MARGIN + 4,   // margin high byte
        AT_INFO + 4,     // 0x4A is also continuous
    ];
    let frame = (0..AT_LINES).chain([good.len() - 1]);
    for at in frame {
        for v in 0..=255u8 {
            if v == good[at] {
                continue;
            }
            let mut bytes = good.clone();
            bytes[at] = v;
            let accepted = validate(HARDWARE, &bytes, usize::MAX).is_ok();
            assert!(
                !accepted || free.contains(&at),
                "byte {at} = {v:#x} accepted"
            );
        }
    }
}

/// Ways to damage a job after its header, each changing a checked quantity.
fn damage(kind: u64, line: usize) -> Vec<u8> {
    let mut bytes = job(1, 150);
    let at = AT_LINES + 93 * line;
    match kind % 5 {
        // Ink on a margin pin.
        0 => bytes[at + 3] |= 0x80,
        // A line that says it is another length.
        1 => bytes[at + 2] = 0x59,
        // A lost line.
        2 => {
            bytes.drain(at..at + 93);
        }
        // Claims another page follows.
        3 => *bytes.last_mut().unwrap() = 0x0C,
        // Cut off in the middle of a line.
        _ => bytes.truncate(at + 40),
    }
    bytes
}

/// LG-P4: every such job is refused by `accepts`.
fn damaged_jobs_are_refused(accepts: fn(&[u8]) -> bool) -> Verdict {
    check_property(
        5,
        &options(200),
        |rng| Ok((rng.next_u64(), (rng.next_u64() % 150) as usize)),
        move |&(kind, line)| !accepts(&damage(kind, line)),
        |case, _| (case, 0),
    )
}

/// The property holds for the real validator, and fails for a mutant that
/// checks only the header and believes the rest.
#[test]
fn a_mutant_that_checks_only_the_header_is_caught() {
    let sound: fn(&[u8]) -> bool = |job| validate(HARDWARE, job, usize::MAX).is_ok();
    let header_only: fn(&[u8]) -> bool = |job| {
        let mut v = QlValidator::new(HARDWARE);
        v.push(&job[..AT_LINES]).is_ok()
    };
    assert_eq!(damaged_jobs_are_refused(sound), Verdict::Pass);
    assert!(matches!(
        damaged_jobs_are_refused(header_only),
        Verdict::Fail { .. }
    ));
    // Both accept the undamaged job, so the mutant is not merely rejecting.
    assert!(sound(&job(1, 150)) && header_only(&job(1, 150)));
}

/// What a lenient reading of a capture reports, without its borrowed bytes.
type Seen = Vec<(Option<u16>, u64, u64)>;

/// Reads `bytes` leniently with the QL table, `chunk` bytes at a time.
fn lenient(bytes: &[u8], chunk: usize) -> (Seen, Option<command_stream::ErrorKind>) {
    let mut parser = StreamParser::new(&TABLE, Mode::Lenient, LIMITS);
    let mut seen = Seen::new();
    let mut sink = |event: Event<'_>| -> Result<(), command_stream::Error> {
        seen.push(match event {
            Event::Command(n) => (Some(n.id), n.offset, n.len),
            Event::Opaque { offset, len } => (None, offset, len),
        });
        Ok(())
    };
    let mut result = Ok(());
    for piece in bytes.chunks(chunk.max(1)) {
        result = parser.push(piece, &mut sink);
        if result.is_err() {
            break;
        }
    }
    if result.is_ok() {
        result = parser.finish(&mut sink);
    }
    (seen, result.err().map(|e| e.kind))
}

/// E4 for capture analysis, which reads hostile input by definition: no panic,
/// bounded heap, bounded events, the same reading in any chunking, and events
/// that lie in order within the input without overlapping.
#[test]
fn fuzz_lenient_reading() {
    let short = job(2, 150);
    let corpus = vec![
        short[..AT_LINES + 93 * 2].to_vec(),
        short[390..AT_LINES + 93].to_vec(),
        CUPS_JOB[..1024.min(CUPS_JOB.len())].to_vec(),
    ];
    let report = fuzz_target(
        &corpus,
        &FuzzOptions {
            max_iterations: 100_000 / SCALE,
            seed: 0x26,
            max_input_len: 4096,
            base_energy: 16,
        },
        |input, coverage| {
            let (result, stats) = measure(|| {
                catch_unwind(AssertUnwindSafe(|| {
                    let step = 1 + usize::from(input.first().copied().unwrap_or(0) % 40);
                    let whole = lenient(input, usize::MAX);
                    assert_eq!(whole, lenient(input, step));
                    // Step budget: every event consumes at least one byte.
                    assert!(whole.0.len() <= input.len());
                    let mut end = 0;
                    for &(_, offset, len) in &whole.0 {
                        assert!(offset >= end && len > 0);
                        end = offset + len;
                    }
                    assert!(end <= input.len() as u64);
                    (
                        whole.0.len(),
                        whole.0.iter().filter(|e| e.0.is_none()).count(),
                    )
                }))
            });
            match (result, stats) {
                (Ok((events, opaque)), Some(s)) if s.bytes_allocated <= 4 << 20 => {
                    coverage.record_edge(events.min(256));
                    coverage.record_edge(300 + opaque.min(64));
                    FuzzOutcome::Pass
                }
                (Ok(_), _) => FuzzOutcome::Oom,
                (Err(_), _) => FuzzOutcome::Crash {
                    kind: "panic".into(),
                    frames: vec!["ql-lenient".into()],
                },
            }
        },
    );
    assert_eq!(report.iterations, 100_000 / SCALE);
    assert!(
        report.is_clean(),
        "ooms={} {:?}",
        report.ooms,
        report.crashes.first().map(|c| &c.minimal_input)
    );
}

/// E4: the validator and the status parser on mutated and arbitrary bytes.
#[test]
fn fuzz_validator_and_status() {
    let short = job(1, 150);
    let corpus = vec![
        short[..AT_LINES + 93 * 2].to_vec(),
        short[390..AT_LINES + 93].to_vec(),
    ];
    let report = fuzz_target(
        &corpus,
        &FuzzOptions {
            max_iterations: 50_000 / SCALE,
            seed: 7,
            max_input_len: 4096,
            base_energy: 16,
        },
        |input, coverage| {
            let (result, stats) = measure(|| {
                catch_unwind(AssertUnwindSafe(|| {
                    // Keep the preamble in half the cases so mutation
                    // reaches past it.
                    let mut bytes = Vec::new();
                    if input.len() % 2 == 0 {
                        bytes.extend_from_slice(&job(1, 150)[..AT_SWITCH]);
                    }
                    bytes.extend_from_slice(input);
                    let step = 1 + usize::from(input.first().copied().unwrap_or(0) % 40);
                    let whole = validate(HARDWARE, &bytes, usize::MAX);
                    assert_eq!(
                        whole.map_err(|e| (e.rule, e.cause)),
                        validate(HARDWARE, &bytes, step).map_err(|e| (e.rule, e.cause))
                    );
                    let _ = parse_status(input);
                    let (used, _) = brother_ql_lang::frame_status(input);
                    assert!(used <= input.len() || input.is_empty());
                }))
            });
            coverage.record_edge(input.len() % 512);
            match (result, stats) {
                (Err(_), _) => FuzzOutcome::Crash {
                    kind: "panic".into(),
                    frames: vec!["ql".into()],
                },
                // Missing statistics fail closed.
                (_, stats) if stats.is_none_or(|s| s.bytes_allocated > 4 << 20) => FuzzOutcome::Oom,
                _ => FuzzOutcome::Pass,
            }
        },
    );
    assert!(
        report.is_clean(),
        "{:?}",
        report.crashes.first().map(|c| &c.minimal_input)
    );
}
