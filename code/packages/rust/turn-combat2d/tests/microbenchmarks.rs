//! # Microbenchmark Suite and Zero-Allocation Verification (VER07) for `turn-combat2d`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s
//! `CountingAllocator`:
//! - zero heap allocation in `advance_to_next_turn` + `next_actor`
//! - zero heap allocation in `resolve_attack` / `resolve_skill`
//! - zero heap allocation in `apply_status` + `tick_statuses`
//! - zero heap allocation in `encode_encounter`, `decode_encounter`, and `encounter_digest`
//! - sabotage detection: an intentional allocation is caught and rejected.

#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::Duration;

use coding_adventures_test_bootstrap::bench::{
    AllocCounter, BenchmarkConfig, BenchmarkHarness, BenchmarkResult, Budget, BudgetVerdict,
};
use coding_adventures_test_bootstrap::counting_alloc;
use coding_adventures_test_bootstrap::manifest::{self, Json};
use coding_adventures_test_bootstrap::run::{self, Ctx, Outcome, Suite};
use coding_adventures_test_bootstrap::Verdict;
use turn_combat2d::{
    decode_encounter, encode_encounter, encounter_digest, Combatant, Element, EncounterState,
    SkillSpec, StatusKind, Team, MAX_SNAPSHOT_BYTES,
};

const FID_BENCH_FAIL: &str = "property-counterexample";

coding_adventures_test_bootstrap::install_counting_allocator!();

fn zero_alloc_ok(result: &BenchmarkResult) -> bool {
    result.budget_verdict.is_acceptable()
        && result.alloc_bytes_per_iter == Some(0.0)
        && !result.unchecked_hard_budgets.contains(&"alloc_bytes")
}

fn fast_bench_config(samples: usize) -> BenchmarkConfig {
    BenchmarkConfig {
        warmup_iterations: 5,
        warmup_max_duration: Duration::from_millis(1),
        min_batch_duration: Duration::from_micros(10),
        max_batch_size: 10_000,
        sample_count: samples,
        seed: 0x9e37_79b9_7f4a_7c15,
    }
}

fn zero_budget() -> Budget {
    Budget {
        max_alloc_bytes: Some(0),
        ..Default::default()
    }
}

fn bench_zero_alloc(name: &str, f: impl FnMut()) -> Verdict {
    let harness = BenchmarkHarness::new(fast_bench_config(15));
    let budget = zero_budget();
    let alloc = AllocCounter::new();
    let res = harness.run_with_counter(name, &budget, &alloc, f);
    if !zero_alloc_ok(&res) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            format!("{name} exceeded zero allocation budget"),
        );
    }
    Verdict::Pass
}

fn sample_encounter() -> EncounterState {
    let mut s = EncounterState::new(0x1234_5678);
    let u0 = Combatant::new(1, Team::Allies, Element::Fire, 500, 100, 30, 10, 40).unwrap();
    let u1 = Combatant::new(2, Team::Enemies, Element::Ice, 500, 100, 25, 12, 35).unwrap();
    s.add_combatant(u0).unwrap();
    s.add_combatant(u1).unwrap();
    s
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_atb_scheduler_zero_alloc(_ctx: &Ctx) -> Verdict {
    let base = sample_encounter();
    bench_zero_alloc("atb_scheduler", || {
        let mut s = base;
        let actor = s.advance_to_next_turn().unwrap();
        let next = s.next_actor();
        black_box((actor, next));
    })
}

fn check_combat_resolution_zero_alloc(_ctx: &Ctx) -> Verdict {
    let base = sample_encounter();
    let skill = SkillSpec::new(5, 1_200, 1_000, 250, Element::Fire, false).unwrap();
    bench_zero_alloc("combat_resolution", || {
        let mut s = base;
        let out = s.resolve_skill(0, 1, &skill).unwrap();
        black_box(out);
    })
}

fn check_status_tick_zero_alloc(_ctx: &Ctx) -> Verdict {
    let base = sample_encounter();
    bench_zero_alloc("status_tick", || {
        let mut s = base;
        s.apply_status(0, StatusKind::Poison, 5, 2).unwrap();
        let rep = s.tick_statuses(0).unwrap();
        black_box(rep);
    })
}

fn check_snapshot_codec_zero_alloc(_ctx: &Ctx) -> Verdict {
    let state = sample_encounter();
    let mut buf = [0u8; MAX_SNAPSHOT_BYTES];
    let mut dst = EncounterState::new(0);
    bench_zero_alloc("snapshot_codec", || {
        let len = encode_encounter(&state, &mut buf).unwrap();
        decode_encounter(&buf[..len], &mut dst).unwrap();
        let dig = encounter_digest(&dst);
        black_box(dig);
    })
}

fn check_sabotage_allocation_detected(_ctx: &Ctx) -> Verdict {
    let harness = BenchmarkHarness::new(fast_bench_config(5));
    let budget = zero_budget();
    let counter = AllocCounter::new();
    let leaky = harness.run_with_counter("sabotage_alloc", &budget, &counter, || {
        black_box(Vec::<u8>::with_capacity(1))
    });
    if !matches!(
        leaky.budget_verdict,
        BudgetVerdict::Failed {
            observed: 1,
            limit: 0,
            ..
        }
    ) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "a closure allocating one byte did not fail the zero-allocation budget",
        );
    }
    let clean = harness.run_with_counter("clean_alloc", &budget, &counter, || {
        black_box(1u64) ^ black_box(2u64)
    });
    if !zero_alloc_ok(&clean) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "a non-allocating closure did not pass the zero-allocation budget",
        );
    }
    Verdict::Pass
}

fn write_bench_manifest(outcomes: &[Outcome]) {
    let Some(path) = manifest::output_path("WARRANT_BENCH_OUT") else {
        return;
    };
    let mut tests: Vec<Json> = outcomes
        .iter()
        .map(|o| {
            Json::obj([
                ("id", Json::str(o.id.clone())),
                ("kind", Json::str("bench")),
                (
                    "verdict",
                    Json::str(if o.passed() { "pass" } else { "fail" }),
                ),
            ])
        })
        .collect();
    tests.sort_by_key(|t| t.render());
    let doc = Json::obj([
        ("schema", Json::str("warrant-bench-evidence-v1")),
        ("module", Json::str("turn-combat2d")),
        ("hw_instruction_counters", Json::str("not-live")),
        (
            "source_sha256",
            Json::str(coding_adventures_sha256::sha256_hex(
                &manifest::source_tree_framing(
                    &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
                )
                .expect("bind bench manifest to src"),
            )),
        ),
        ("tests", Json::Arr(tests)),
    ]);
    manifest::write(&path, &doc).expect("write bench manifest");
}

fn main() {
    let mut suite = Suite::new();
    suite.add(
        "bench/alloc/counting_allocator_is_live",
        check_counting_allocator_is_live,
    );
    suite.add(
        "bench/atb_scheduler/zero_alloc",
        check_atb_scheduler_zero_alloc,
    );
    suite.add(
        "bench/combat_resolution/zero_alloc",
        check_combat_resolution_zero_alloc,
    );
    suite.add("bench/status_tick/zero_alloc", check_status_tick_zero_alloc);
    suite.add(
        "bench/snapshot_codec/zero_alloc",
        check_snapshot_codec_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
