//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `particles2d-pool`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s
//! `CountingAllocator`:
//! - zero heap allocation in `emit_burst` (`DropNew` and `OverwriteOldest`, up to `MAX_BURST = 256`)
//! - zero heap allocation in `step` (full `4_096`-particle pool with gravity, drag, lerp, expiration)
//! - zero heap allocation in `clear`
//! - zero heap allocation in `snapshot_particles`
//! - zero heap allocation in `state_digest`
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
use particles2d_pool::{
    EmitterSpec, OverflowPolicy, ParticlePool, ParticleSnapshot, MAX_BURST, MAX_PARTICLES, Q8_ONE,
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

fn sample_spec(count: u16, ttl_min: u16, ttl_max: u16) -> EmitterSpec {
    EmitterSpec {
        origin_x_q8: 100 * Q8_ONE,
        origin_y_q8: 100 * Q8_ONE,
        count,
        speed_min_q8: Q8_ONE,
        speed_max_q8: 4 * Q8_ONE,
        gravity_y_q8: 32,
        drag_shift: 3,
        ttl_min,
        ttl_max,
        size_px: 2,
        color_start_rgba: 0xFFFF_00FF,
        color_end_rgba: 0xFF00_0000,
        kind: 1,
        spread_mask: 0xFF,
    }
}

fn fill_pool(pool: &mut ParticlePool, ttl_min: u16, ttl_max: u16) {
    let spec = sample_spec(MAX_BURST, ttl_min, ttl_max);
    let bursts = (pool.capacity() / usize::from(MAX_BURST)).max(1);
    for i in 0..bursts {
        pool.emit_burst(&spec, i as u64).expect("fill burst");
    }
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_emit_burst_drop_new_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut pool = ParticlePool::new(512, OverflowPolicy::DropNew).expect("pool");
    let spec = sample_spec(MAX_BURST, 4, 8);
    let mut seed = 1_u64;

    bench_zero_alloc("emit_burst_drop_new_zero_alloc", || {
        seed = seed.wrapping_add(1);
        if pool.is_full() {
            pool.clear();
        }
        let rep = pool
            .emit_burst(black_box(&spec), black_box(seed))
            .expect("emit_burst");
        black_box(rep);
    })
}

fn check_emit_burst_overwrite_oldest_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut pool = ParticlePool::new(512, OverflowPolicy::OverwriteOldest).expect("pool");
    fill_pool(&mut pool, 100, 100);
    let spec = sample_spec(64, 10, 30);
    let mut seed = 1_u64;

    bench_zero_alloc("emit_burst_overwrite_oldest_zero_alloc", || {
        seed = seed.wrapping_add(1);
        let rep = pool
            .emit_burst(black_box(&spec), black_box(seed))
            .expect("emit_burst");
        black_box(rep);
    })
}

fn check_step_4096_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut pool = ParticlePool::new(MAX_PARTICLES, OverflowPolicy::OverwriteOldest).expect("pool");
    fill_pool(&mut pool, 2, 16);
    let refill_spec = sample_spec(MAX_BURST, 2, 16);
    let mut seed = 1_u64;

    bench_zero_alloc("step_4096_zero_alloc", || {
        seed = seed.wrapping_add(1);
        pool.emit_burst(black_box(&refill_spec), black_box(seed))
            .expect("refill");
        let rep = pool.step(black_box(32), black_box(3)).expect("step");
        black_box(rep);
    })
}

fn check_clear_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut pool = ParticlePool::new(MAX_PARTICLES, OverflowPolicy::DropNew).expect("pool");
    let spec = sample_spec(MAX_BURST, 8, 16);

    bench_zero_alloc("clear_4096_zero_alloc", || {
        pool.emit_burst(black_box(&spec), black_box(42))
            .expect("emit");
        pool.clear();
        black_box(pool.live_count());
    })
}

fn check_snapshot_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut pool = ParticlePool::new(MAX_PARTICLES, OverflowPolicy::DropNew).expect("pool");
    fill_pool(&mut pool, 20, 40);
    let mut out = vec![ParticleSnapshot::default(); MAX_PARTICLES];

    bench_zero_alloc("snapshot_4096_zero_alloc", || {
        let n = black_box(&pool).snapshot_particles(black_box(&mut out));
        black_box(n);
    })
}

fn check_state_digest_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut pool = ParticlePool::new(MAX_PARTICLES, OverflowPolicy::DropNew).expect("pool");
    fill_pool(&mut pool, 20, 40);

    bench_zero_alloc("state_digest_4096_zero_alloc", || {
        let digest = black_box(&pool).state_digest();
        black_box(digest);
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
        ("module", Json::str("particles2d_pool")),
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
        "bench/emit/emit_burst_drop_new_zero_alloc",
        check_emit_burst_drop_new_zero_alloc,
    );
    suite.add(
        "bench/emit/emit_burst_overwrite_oldest_zero_alloc",
        check_emit_burst_overwrite_oldest_zero_alloc,
    );
    suite.add(
        "bench/step/step_4096_particles_zero_alloc",
        check_step_4096_zero_alloc,
    );
    suite.add(
        "bench/clear/clear_4096_particles_zero_alloc",
        check_clear_zero_alloc,
    );
    suite.add(
        "bench/snapshot/snapshot_4096_particles_zero_alloc",
        check_snapshot_zero_alloc,
    );
    suite.add(
        "bench/digest/state_digest_4096_particles_zero_alloc",
        check_state_digest_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
