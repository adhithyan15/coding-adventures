//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `game-entity-handles`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s
//! `CountingAllocator`:
//! - zero heap allocation in `EntityAllocator::spawn` + `despawn`
//! - zero heap allocation in `EntityAllocator::clear_reset`
//! - zero heap allocation in `SparseSet::insert` + `get` + `remove`
//! - zero heap allocation in `TickScheduler::plan_tick`
//! - sabotage detection: an intentional 1-byte allocation is caught and rejected.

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
use game_entity_handles::{EntityAllocator, SparseSet, TickScheduler};

const FID_BENCH_FAIL: &str = "property-counterexample";

coding_adventures_test_bootstrap::install_counting_allocator!();

fn zero_alloc_ok(result: &BenchmarkResult) -> bool {
    result.budget_verdict.is_acceptable()
        && result.alloc_bytes_per_iter == Some(0.0)
        && !result.unchecked_hard_budgets.contains(&"alloc_bytes")
}

fn fast_bench_config(samples: usize) -> BenchmarkConfig {
    BenchmarkConfig {
        warmup_iterations: 8,
        warmup_max_duration: Duration::from_millis(1),
        min_batch_duration: Duration::from_micros(10),
        max_batch_size: 50_000,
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
    let harness = BenchmarkHarness::new(fast_bench_config(20));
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

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_spawn_despawn_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut alloc = EntityAllocator::new(64).expect("allocator");
    bench_zero_alloc("allocator_spawn_despawn_zero_alloc", || {
        let id = alloc.spawn().expect("spawn");
        let alive = alloc.is_alive(black_box(id));
        black_box(alive);
        if alloc.despawn(id).is_err() || alloc.retired_count() > 0 {
            // Re-seed if somehow exhausted (never happens in bench window).
            alloc.clear_reset();
        }
    })
}

fn check_clear_reset_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut alloc = EntityAllocator::new(64).expect("allocator");
    bench_zero_alloc("allocator_clear_reset_zero_alloc", || {
        for _ in 0..8 {
            let _ = alloc.spawn().expect("spawn");
        }
        alloc.clear_reset();
        black_box(alloc.len());
        if alloc.available_count() == 0 {
            panic!("allocator unexpectedly exhausted");
        }
    })
}

fn check_sparse_set_insert_remove_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut alloc = EntityAllocator::new(64).expect("allocator");
    let e0 = alloc.spawn().expect("e0");
    let e1 = alloc.spawn().expect("e1");
    let mut store = SparseSet::<u64>::with_capacity(64).expect("sparse_set");
    store.insert(e0, 11).expect("seed e0");

    let mut counter = 0_u64;
    bench_zero_alloc("sparse_set_insert_remove_zero_alloc", || {
        counter = counter.wrapping_add(1);
        let _ = store
            .insert(black_box(e1), black_box(counter))
            .expect("insert");
        let got = store.get(black_box(e1)).copied();
        black_box(got);
        let removed = store.remove(black_box(e1)).expect("remove");
        black_box(removed);
    })
}

fn check_plan_tick_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut sched = TickScheduler::with_capacity(16).expect("scheduler");
    for id in 0..8_u32 {
        sched
            .register_system(id, (id % 3) as u16, -(id as i16), (id % 4) + 1, id % 2)
            .expect("register");
    }
    let mut out = [0_u32; 16];
    let mut tick = 0_u64;
    bench_zero_alloc("scheduler_plan_tick_zero_alloc", || {
        tick = tick.wrapping_add(1);
        let n = sched
            .plan_tick(black_box(tick), black_box(&mut out))
            .expect("plan_tick");
        black_box(n);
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
        ("module", Json::str("game_entity_handles")),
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
        "bench/allocator/spawn_despawn_zero_alloc",
        check_spawn_despawn_zero_alloc,
    );
    suite.add(
        "bench/allocator/clear_reset_zero_alloc",
        check_clear_reset_zero_alloc,
    );
    suite.add(
        "bench/sparse_set/insert_remove_zero_alloc",
        check_sparse_set_insert_remove_zero_alloc,
    );
    suite.add(
        "bench/scheduler/plan_tick_zero_alloc",
        check_plan_tick_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
