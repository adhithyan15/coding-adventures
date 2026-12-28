//! Coverage-guided fuzzing of every byte entry point (VER06).
//!
//! For each input the target asks for three things: no panic (the guarded
//! runner turns one into a finding), bounded work and allocation, and that
//! whatever is accepted survives a round trip.

#[path = "support/counter.rs"]
mod counter;

use coding_adventures_test_bootstrap::fuzz::{
    fuzz_target_guarded, Budgets, CoverageBitmap, FuzzOptions, FuzzOutcome,
};
use counter::Counter;
use mosaic_app_core::{
    decode_event, decode_slots, dispatch_bytes, encode_event, encode_slots, Caps, Limits, SeamError,
};

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Small caps, so the mutator reaches the far side of every one of them.
const SMALL: Limits = Limits {
    max_bytes: 512,
    max_depth: 6,
    max_values: 48,
    max_text_bytes: 128,
};
const ITERATIONS: usize = 50_000;

/// One coverage edge per kind of answer, so inputs that reach a new one are
/// kept and mutated further.
fn edge(error: SeamError) -> usize {
    use SeamError::*;
    match error {
        TooLarge => 1,
        NotUtf8 => 2,
        Truncated => 3,
        Malformed => 4,
        TooDeep => 5,
        TooManyValues => 6,
        TooMuchText => 7,
        DuplicateKey => 8,
        NotAnObject => 9,
        MissingMember => 10,
        UnknownMember => 11,
        WrongType => 12,
        BadName => 13,
        BadNumber => 14,
        UnknownEvent => 15,
        Rejected(_) => 16,
        Unsupported => 17,
    }
}

fn check(input: &[u8], coverage: &mut CoverageBitmap) -> bool {
    let event_ok = match decode_event(input, &SMALL) {
        Ok(event) => {
            coverage.record_edge(100);
            encode_event(&event, &Limits::EVENT)
                .and_then(|bytes| decode_event(&bytes, &Limits::EVENT))
                == Ok(event)
        }
        Err(error) => {
            coverage.record_edge(edge(error));
            true
        }
    };
    let slots_ok = match decode_slots(input, &SMALL) {
        Ok(slots) => {
            coverage.record_edge(101);
            encode_slots(&slots, &Limits::SLOTS)
                .and_then(|bytes| decode_slots(&bytes, &Limits::SLOTS))
                == Ok(slots)
        }
        Err(error) => {
            coverage.record_edge(32 + edge(error));
            true
        }
    };
    let mut core = Counter { count: 1 };
    let caps = Caps {
        event: SMALL,
        slots: SMALL,
    };
    let step_ok = match dispatch_bytes(&mut core, input, &caps) {
        Ok(slots) => {
            coverage.record_edge(102);
            decode_slots(&slots, &SMALL).is_ok()
        }
        Err(error) => {
            coverage.record_edge(64 + edge(error));
            core.count == 1
        }
    };
    event_ok && slots_ok && step_ok
}

#[test]
fn hostile_bytes_are_refused_without_panic_or_runaway() {
    let seeds: Vec<Vec<u8>> = [
        r#"{"name":"onAdd","payload":{"value":"41"}}"#,
        r#"{"name":"onReset","payload":null}"#,
        r#"{"count":0,"list":[1,-2.5e3,true,"é\u0041\ud834\udd1e"]}"#,
        r#"{"a":1,"a":2}"#,
        "[[[[[[[[]]]]]]]]",
        r#"{"name":"onAdd","payload":{"value":"#,
    ]
    .iter()
    .map(|seed| seed.as_bytes().to_vec())
    // One seed past each size cap: the mutator rarely grows that far alone.
    .chain([
        vec![b' '; SMALL.max_bytes + 1],
        format!("[{}0]", "0,".repeat(SMALL.max_values)).into_bytes(),
        format!("\"{}\"", "t".repeat(SMALL.max_text_bytes + 1)).into_bytes(),
    ])
    .collect();
    let budgets = Budgets {
        max_steps: Some(4),
        max_alloc_bytes: Some(1 << 20),
        ..Budgets::default()
    };
    for seed in [1_u64, 2] {
        // Which answers the campaign reached: a fuzzer that only ever sees
        // "not JSON" has tested very little.
        let mut reached = CoverageBitmap::new();
        let found = fuzz_target_guarded(
            &seeds,
            &FuzzOptions {
                max_iterations: ITERATIONS,
                seed,
                max_input_len: 1024,
                ..FuzzOptions::default()
            },
            &budgets,
            |input, coverage, steps| {
                steps.tick();
                let passed = check(input, coverage);
                reached.merge(coverage);
                if passed {
                    FuzzOutcome::Pass
                } else {
                    FuzzOutcome::Crash {
                        kind: "seam-property".to_owned(),
                        frames: vec!["round trip or atomicity".to_owned()],
                    }
                }
            },
        )
        .expect("the counting allocator is installed above");
        assert!(
            found.is_clean(),
            "{:?}",
            found.failure_lines("mosaic-app-core")
        );
        // Accepted events, slots and steps, and every refusal that bytes
        // can produce under these caps.
        use SeamError::*;
        let refusals = [
            TooLarge,
            NotUtf8,
            Truncated,
            Malformed,
            TooDeep,
            TooManyValues,
            TooMuchText,
            DuplicateKey,
            NotAnObject,
            MissingMember,
            UnknownMember,
            BadName,
        ];
        for wanted in [100, 101, 102].into_iter().chain(refusals.map(edge)) {
            let seen = [0, 32, 64]
                .iter()
                .any(|base| reached.has_edge(base + wanted));
            assert!(seen, "seed {seed} never reached edge {wanted}");
        }
        println!("fuzz seed {seed}: {} iterations", found.report.iterations);
    }
}
