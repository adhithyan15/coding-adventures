//! # Allocation ceiling (VER06 §10.3, #22650 §4)
//!
//! This binary installs the counting allocator, which is what makes a ceiling
//! checkable. `fuzz_alloc_uninstalled.rs` is the same request without it.

use coding_adventures_test_bootstrap::fuzz::{
    fuzz_target_with, FuzzLimits, FuzzOptions, FuzzOutcome,
};
use coding_adventures_test_bootstrap::pbt::{check_property, gen_bytes_slice, gen_u8, PbtOptions};
use coding_adventures_test_bootstrap::Verdict;

coding_adventures_test_bootstrap::install_counting_allocator!();

const CEILING: u64 = 64 * 1024;

fn options(max_iterations: usize) -> FuzzOptions {
    FuzzOptions {
        max_iterations,
        seed: 7,
        max_input_len: 32,
        base_energy: 4,
    }
}

fn limits() -> FuzzLimits<'static> {
    FuzzLimits::default().max_alloc_bytes(CEILING)
}

fn hoards_on(input: &[u8], magic: u8) -> FuzzOutcome {
    if input.contains(&magic) {
        std::hint::black_box(vec![0u8; 2 * CEILING as usize]);
    }
    FuzzOutcome::Pass
}

#[test]
fn an_allocating_target_is_a_minimized_oom() {
    let report = fuzz_target_with(&[vec![1, 2, 0xEE]], &options(20), &limits(), |i, _, _| {
        hoards_on(i, 0xEE)
    })
    .expect("allocator installed");
    assert!(report.ooms >= 1);
    assert_eq!(report.oom_witness.unwrap().minimal_input, vec![0xEE]);
    assert_eq!(report.timeouts, 0);
}

#[test]
fn property_every_hoarding_target_yields_a_witness_that_still_hoards() {
    let opts = PbtOptions {
        num_tests: 30,
        max_retries: 0,
        max_shrink_steps: 0,
        is_ci: false,
    };
    let verdict = check_property(
        13,
        &opts,
        |rng| Ok((gen_u8(rng), gen_bytes_slice(rng, 0, 12), gen_u8(rng))),
        |(magic, junk, at)| {
            let mut seed = junk.clone();
            seed.insert(usize::from(*at) % (junk.len() + 1), *magic);
            let report = fuzz_target_with(&[seed], &options(5), &limits(), |i, _, _| {
                hoards_on(i, *magic)
            })
            .expect("allocator installed");
            report.ooms >= 1
                && report.crashes.is_empty()
                && report
                    .oom_witness
                    .is_some_and(|w| w.minimal_input == [*magic])
        },
        |c, _| (c, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

#[test]
fn a_frugal_target_is_clean() {
    let report = fuzz_target_with(&[vec![1; 8]], &options(100), &limits(), |i, _, _| {
        std::hint::black_box(i.to_vec());
        FuzzOutcome::Pass
    })
    .expect("allocator installed");
    assert!(report.is_clean(), "{report:?}");
}

/// A target that grows without end but polls is stopped at the ceiling rather
/// than when the machine runs out. The escape hatch bounds a broken engine.
#[test]
fn a_polling_hoarder_is_stopped_at_a_tick() {
    let mut largest = 0;
    let report = fuzz_target_with(&[vec![1]], &options(0), &limits(), |_, _, budget| {
        let mut kept = Vec::new();
        while kept.len() < 10_000 {
            kept.push(vec![0u8; 1024]);
            largest = largest.max(kept.len());
            budget.tick();
        }
        FuzzOutcome::Pass
    })
    .expect("allocator installed");
    assert_eq!(report.ooms, 1);
    assert!(largest <= CEILING as usize / 1024 + 1, "{largest}");
}

/// Fault: the target allocates far past the ceiling while panicking. The
/// finding is the crash; the panic's own memory never turns it into an OOM.
#[test]
fn fault_allocating_during_a_panic_stays_a_crash() {
    let report = fuzz_target_with(&[vec![1]], &options(0), &limits(), |_, _, _| {
        panic!("{}", "x".repeat(4 * CEILING as usize));
    })
    .expect("allocator installed");
    assert_eq!(report.ooms, 0);
    assert_eq!(report.crashes.len(), 1);
    let message = report.crashes[0].panic_message().unwrap();
    assert_eq!(message.len(), 4096, "the stored message is bounded");
}
