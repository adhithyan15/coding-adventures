//! Fuzzing (VER06) with fixed seeds: the parser is total and bounded on any
//! bytes, and the runner is total on anything a driver reports.

mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use common::*;
use mosaic_host_vectors::corpus::COUNTER;
use mosaic_host_vectors::parse::{parse, MAX_BYTES};
use mosaic_host_vectors::run::*;
use mosaic_host_vectors::schema::*;

const ITERATIONS: usize = 20_000;

fn outcome(check: impl FnOnce() -> bool) -> FuzzOutcome {
    match catch_unwind(AssertUnwindSafe(check)) {
        Ok(true) => FuzzOutcome::Pass,
        Ok(false) => FuzzOutcome::Crash {
            kind: "property".into(),
            frames: vec![],
        },
        Err(_) => FuzzOutcome::Crash {
            kind: "panic".into(),
            frames: vec![],
        },
    }
}

fn seeds() -> Vec<Vec<u8>> {
    let mut seeds: Vec<Vec<u8>> = COUNTER.iter().map(|(_, s)| s.as_bytes().to_vec()).collect();
    seeds.push(FULL.as_bytes().to_vec());
    seeds
}

#[test]
fn the_parser_is_total_and_its_errors_are_clean() {
    let options = FuzzOptions {
        max_iterations: ITERATIONS,
        seed: 0x0096_0001,
        max_input_len: MAX_BYTES + 16,
        base_energy: 10,
    };
    let report = fuzz_target(&seeds(), &options, |input, _| {
        outcome(|| match parse(input) {
            Ok(vector) => !vector.name.is_empty(),
            Err(error) => {
                let text = error.to_string();
                text.len() < 256 && text.bytes().all(|b| (0x20..0x7f).contains(&b))
            }
        })
    });
    assert!(report.is_clean(), "crashes: {}", report.crashes.len());
}

/// Build an observation out of arbitrary bytes.
fn observation(bytes: &[u8]) -> Observation {
    let vector = parse(FULL.as_bytes()).expect("FULL parses");
    let mut seen = faithful(&vector, DriveMode::Input);
    for pair in bytes.chunks(2) {
        let at = usize::from(*pair.get(1).unwrap_or(&0));
        match pair[0] % 8 {
            0 if !seen.dispatched.is_empty() => {
                seen.dispatched.remove(at % seen.dispatched.len());
            }
            1 => seen.port_calls.extend(seen.port_calls.first().cloned()),
            2 if !seen.tree.is_empty() => {
                let index = at % seen.tree.len();
                seen.tree[index].role = Role::ALL[at % Role::ALL.len()];
            }
            3 => seen.tree.extend(seen.tree.first().cloned()),
            4 => seen.props = None,
            5 => seen.snapshot = Some(Vec::new()),
            6 => seen.outcomes = None,
            _ => {
                if let Some(first) = seen.dispatched.first_mut() {
                    first.actor = Actor::Agent;
                }
            }
        }
    }
    seen
}

#[test]
fn the_runner_is_total_on_hostile_observations() {
    let vector = parse(FULL.as_bytes()).unwrap();
    let options = FuzzOptions {
        max_iterations: 2_000,
        seed: 0x0096_0002,
        max_input_len: 64,
        base_energy: 4,
    };
    let report = fuzz_target(&[vec![0, 0]], &options, |input, _| {
        outcome(|| {
            let clock = FakeClock::default();
            let mut driver = FakeDriver::new(DriveMode::Input, observation(input), &clock);
            let drivers = Drivers {
                core: None,
                input: Some(&mut driver),
                agent: None,
            };
            let result = run(
                &vector,
                Profile::AndroidPhone,
                drivers,
                &clock,
                RunLimits::default(),
            );
            // With no agent driver, nothing may ever be a pass.
            result.status != Status::Pass && result.to_string().len() < 512
        })
    });
    assert!(report.is_clean(), "crashes: {}", report.crashes.len());
}
