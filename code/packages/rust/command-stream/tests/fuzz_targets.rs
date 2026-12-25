//! E4: the stream, record and tree engines on arbitrary and mutated bytes.
//! A case fails on a panic, on more than 1 MiB of heap, or on a broken
//! invariant (contiguous spans, bounded steps and buffer, chunk equivalence,
//! identical re-encoding).

mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use command_stream::listing::Listing;
use command_stream::stream::Mode;
use common::*;

coding_adventures_test_bootstrap::install_counting_allocator!();

const SCALE: usize = if cfg!(debug_assertions) { 10 } else { 1 };
const MAX_BYTES_PER_CASE: u64 = 1024 * 1024;

fn drive(name: &str, corpus: &[Vec<u8>], iterations: usize, case: impl Fn(&[u8])) {
    let options = FuzzOptions {
        max_iterations: iterations / SCALE,
        seed: 0xC0DE,
        max_input_len: 4096,
        base_energy: 16,
    };
    let report = fuzz_target(corpus, &options, |input, coverage| {
        let (result, stats) = measure(|| catch_unwind(AssertUnwindSafe(|| case(input))));
        coverage.record_edge(input.len() % 512);
        coverage.record_edge(512 + usize::from(input.first().copied().unwrap_or(0)));
        match (result, stats) {
            (Err(_), _) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec![name.into()],
            },
            (_, Some(s)) if s.bytes_allocated > MAX_BYTES_PER_CASE => FuzzOutcome::Oom,
            _ => FuzzOutcome::Pass,
        }
    });
    assert!(
        report.is_clean(),
        "{name}: {:?}",
        report.crashes.first().map(|c| &c.minimal_input)
    );
}

#[test]
fn stream() {
    let corpus = vec![
        b"\0\0H\x00\x01L\x03abcTxy;I\x01\x00\x02\x00pq\x1bAB\x1b\x02E".to_vec(),
        b"B\x10\0\0\0aaaaaaaaaaaaaaaa".to_vec(),
    ];
    drive("stream", &corpus, 100_000, |input| {
        let step = usize::from(input.first().copied().unwrap_or(1) % 17) + 1;
        for mode in [Mode::Strict, Mode::Lenient] {
            let whole = run(&TOY, mode, LIMITS, input, &[usize::MAX]);
            assert_eq!(whole, run(&TOY, mode, LIMITS, input, &[step]));
            if mode == Mode::Lenient && whole.1.is_ok() {
                let end = whole.0.iter().fold(0, |at, e| {
                    assert_eq!(e.0, at);
                    at + e.1
                });
                assert_eq!(end, input.len() as u64);
            }
        }
    });
}

#[test]
fn record() {
    let corpus = vec![MIXED.encode(&mixed_values(&[b"ab", b"c"], b"zz")).unwrap()];
    drive("record", &corpus, 200_000, |input| {
        if let Ok(values) = MIXED.parse_exact(input) {
            assert_eq!(MIXED.encode(&values).unwrap(), input);
            MIXED.describe(&values, &mut Listing::new(256));
        }
        if let Ok((values, used)) = MIXED.split(input, u64::MAX) {
            assert!(used <= input.len());
            let _ = MIXED.validate(&values, u64::MAX);
        }
    });
}

#[test]
fn tree() {
    let corpus = vec![
        TREE_BYTES.to_vec(),
        vec![5, 1, 12, 0, 0, 7, 3, 5, 3, 3, 2, 9],
    ];
    drive("tree", &corpus, 200_000, |input| {
        if let Ok(nodes) = TREE.parse(input) {
            assert!(nodes.len() <= 64 && nodes.iter().all(|n| n.depth <= 6));
            assert_eq!(TREE.encode(&nodes).unwrap(), input);
            TREE.describe(&nodes, &mut Listing::new(256));
        }
    });
}
