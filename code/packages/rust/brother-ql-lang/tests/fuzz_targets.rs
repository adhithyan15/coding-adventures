//! E4: seeded mutation fuzzing of every entry point that reads bytes, with a
//! heap budget. Debug builds run at least 10,000 cases a target, release ten
//! times that. No target may panic, over-allocate or disagree with itself
//! across chunkings.

mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};

use brother_ql_lang::table::LIMITS;
use brother_ql_lang::{
    frame_status, parse_status, DecodeError, DecodedEvent, Job, QlDecoder, TABLE,
};
use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use command_stream::stream::{Event, Mode, StreamParser};
use common::*;

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Cases per target.
const CASES: usize = if cfg!(debug_assertions) {
    10_000
} else {
    100_000
};

/// The heap one case may use.
const HEAP: u64 = 4 << 20;

/// Runs one target and fails on any panic, heap overrun or lost case.
fn fuzz(name: &str, seed: u64, corpus: Vec<Vec<u8>>, target: impl Fn(&[u8]) -> usize) {
    let report = fuzz_target(
        &corpus,
        &FuzzOptions {
            max_iterations: CASES,
            seed,
            max_input_len: 4096,
            base_energy: 16,
        },
        |input, coverage| {
            let (result, stats) = measure(|| catch_unwind(AssertUnwindSafe(|| target(input))));
            coverage.record_edge(input.len() % 512);
            match result {
                Err(_) => FuzzOutcome::Crash {
                    kind: "panic".into(),
                    frames: vec![name.into()],
                },
                // Missing statistics fail closed.
                Ok(edge) if stats.is_some_and(|s| s.bytes_allocated <= HEAP) => {
                    coverage.record_edge(600 + edge.min(256));
                    FuzzOutcome::Pass
                }
                Ok(_) => FuzzOutcome::Oom,
            }
        },
    );
    assert_eq!(report.iterations, CASES, "{name}");
    assert!(
        report.is_clean(),
        "{name}: ooms={} {:?}",
        report.ooms,
        report.crashes.first().map(|c| &c.minimal_input)
    );
}

/// The start of a good job, so that mutation reaches past the preamble.
fn corpus() -> Vec<Vec<u8>> {
    let short = job(2, 150);
    vec![
        short[..AT_LINES + 93 * 2].to_vec(),
        short[390..AT_LINES + 93].to_vec(),
        CUPS_JOB[..1024].to_vec(),
    ]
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

/// Capture analysis reads hostile input by definition: the same reading in
/// any chunking, with events in order, inside the input and not overlapping.
#[test]
fn fuzz_lenient_reading() {
    fuzz("ql-lenient", 0x26, corpus(), |input| {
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
        whole.0.len()
    });
}

/// Half the cases keep the preamble and the page header.
fn with_head(input: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    if input.len().is_multiple_of(2) {
        bytes.extend_from_slice(&job(1, 150)[..AT_SWITCH]);
    }
    bytes.extend_from_slice(input);
    bytes
}

#[test]
fn fuzz_validator_and_status() {
    fuzz("ql-validator", 7, corpus(), |input| {
        let bytes = with_head(input);
        let step = 1 + usize::from(input.first().copied().unwrap_or(0) % 40);
        let whole = validate(HARDWARE, &bytes, usize::MAX);
        assert_eq!(
            whole.map_err(|e| (e.rule, e.cause)),
            validate(HARDWARE, &bytes, step).map_err(|e| (e.rule, e.cause))
        );
        let _ = parse_status(input);
        let (used, _) = frame_status(input);
        assert!(used <= input.len() || input.is_empty());
        usize::from(whole.is_ok())
    });
}

/// Whatever `parse` accepts, `write` reproduces; whatever it refuses, the
/// validator refuses too. A whole small job is edited, so that both happen.
#[test]
fn fuzz_parse_and_write() {
    let base = job(1, 150);
    fuzz("ql-ast", 8, corpus(), |input| {
        // Each three bytes are one edit: where, and the new value.
        let mut bytes = base.clone();
        for edit in input.as_chunks::<3>().0.iter().take(4) {
            let at = usize::from(u16::from_le_bytes([edit[0], edit[1]]));
            // Mostly the header, where the choices are.
            let at = if edit[2] & 1 == 0 {
                at % AT_LINES
            } else {
                at % bytes.len()
            };
            bytes[at] = edit[2];
        }
        match Job::parse(&bytes, &MODEL) {
            Ok(tree) => {
                assert_eq!(tree.write(&MODEL).as_deref(), Ok(&bytes[..]));
                1
            }
            Err(_) => {
                assert!(validate(HARDWARE, &bytes, usize::MAX).is_err());
                0
            }
        }
    });
}

type Decoded = (Vec<DecodedEvent>, Option<DecodeError>);

fn decode(bytes: &[u8], chunk: usize) -> Decoded {
    let mut decoder = QlDecoder::new(MODEL);
    let mut events = Vec::new();
    for piece in bytes.chunks(chunk.max(1)) {
        match decoder.push(piece) {
            Ok(more) => events.extend(more),
            Err(failed) => {
                events.extend(failed.events);
                return (events, Some(failed.error));
            }
        }
        assert!(decoder.lines_buffered() <= MODEL.max_lines);
    }
    match decoder.finish() {
        Ok(()) => (events, None),
        Err(e) => (events, Some(e)),
    }
}

#[test]
fn fuzz_decoder() {
    let mut seeds = corpus();
    seeds.push(job(1, 150)[..AT_LINES + 93 * 3].to_vec());
    fuzz("ql-decoder", 9, seeds, |input| {
        let bytes = with_head(input);
        let step = 1 + usize::from(input.first().copied().unwrap_or(0) % 40);
        let whole = decode(&bytes, usize::MAX);
        assert_eq!(whole, decode(&bytes, step));
        // Output is in proportion to input.
        assert!(whole.0.len() <= bytes.len());
        match whole.1 {
            Some(e) => e.kind as usize,
            None => 64 + whole.0.len(),
        }
    });
}
