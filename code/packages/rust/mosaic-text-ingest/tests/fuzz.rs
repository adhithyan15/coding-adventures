//! A fuzz campaign over arbitrary bytes, under an allocation budget (VER06).
//! The first three bytes of each input choose the limits; the rest is the
//! text. Inputs are never printed.

mod common;

use coding_adventures_test_bootstrap::fuzz::{
    fuzz_target_guarded, Budgets, FuzzOptions, FuzzOutcome,
};
use common::promises_hold;
use mosaic_text_ingest::{ingest_bytes, Limits, Origin, Overflow, Shape, Utf8};

coding_adventures_test_bootstrap::install_counting_allocator!();

const ITERATIONS: usize = 30_000;
const MAX_INPUT: usize = 1024;

fn limits_from(head: &[u8]) -> Limits {
    let at = |i: usize| head.get(i).copied().unwrap_or(0);
    Limits {
        max_input_bytes: MAX_INPUT,
        max_bytes: usize::from(at(0)),
        max_chars: usize::from(at(1)),
        shape: [Shape::Label, Shape::Line, Shape::Block][usize::from(at(2) % 3)],
        utf8: if at(2) & 4 == 0 {
            Utf8::Refuse
        } else {
            Utf8::Replace
        },
        overflow: if at(2) & 8 == 0 {
            Overflow::Refuse
        } else {
            Overflow::Truncate
        },
    }
}

fn corpus() -> Vec<Vec<u8>> {
    [
        &b"\xff\xff\x00Save"[..],
        b"\x07\x03\x08  a\xc2\xad b\r\n",
        b"\x40\x40\x0d\xe2\x80\x8b\xf3\xa0\x81\x81\xff\xc0",
        b"\x08\x08\x09a\xe2\x80\xae\xcc\x81\xf0\x9f\x87\xba",
    ]
    .iter()
    .map(|s| s.to_vec())
    .collect()
}

#[test]
fn fuzz_arbitrary_bytes() {
    let options = FuzzOptions {
        max_iterations: ITERATIONS,
        seed: 0x9706_1001,
        max_input_len: MAX_INPUT,
        ..FuzzOptions::default()
    };
    let budgets = Budgets {
        max_steps: Some(8),
        // Four ingests (the coverage call, the call, its second pass and the
        // uncapped run), each making one buffer at most three times the input.
        // Granting it (`Memory::grant`) allocates nothing.
        max_alloc_bytes: Some(32 * MAX_INPUT as u64),
        ..Budgets::default()
    };
    let guarded = fuzz_target_guarded(&corpus(), &options, &budgets, |input, coverage, steps| {
        steps.tick();
        let (head, body) = input.split_at(input.len().min(3));
        let limits = limits_from(head);
        coverage.record_edge(body.len().min(1000));
        coverage.record_edge(1001 + usize::from(body.first().copied().unwrap_or(0)));
        coverage
            .record_edge(1300 + usize::from(ingest_bytes(body, Origin::Remote, &limits).is_ok()));
        promises_hold(body, &limits);
        steps.tick();
        FuzzOutcome::Pass
    })
    .expect("the counting allocator is installed");
    assert_eq!(guarded.report.iterations, ITERATIONS);
    assert!(
        guarded.is_clean(),
        "{:?}",
        guarded.failure_lines("mosaic-text-ingest")
    );
}
