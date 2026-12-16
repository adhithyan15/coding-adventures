//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `physics2d-kinematic`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s
//! `CountingAllocator`:
//! - zero heap allocation in `step_body` (platformer multi-substep swept-AABB)
//! - zero heap allocation in `step_topdown_body` (8-way wall sliding)
//! - zero heap allocation in `TileColliderGrid::set_tile` / `get_tile` / `fill`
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
use physics2d_kinematic::{
    step_body, step_topdown_body, KinematicBody2D, KinematicConfig, KinematicInput,
    TileColliderGrid, TileSolidity, DEFAULT_TILE_SUBPX,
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

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_step_body_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut grid = TileColliderGrid::new(32, 16, DEFAULT_TILE_SUBPX).expect("grid");
    grid.fill_rect(0, 14, 32, 2, TileSolidity::Solid)
        .expect("floor");
    grid.fill_rect(10, 10, 4, 1, TileSolidity::OneWayPlatform)
        .expect("platform");
    grid.set_tile(20, 13, TileSolidity::Hazard).expect("hazard");

    let cfg = KinematicConfig::default();
    let mut body = KinematicBody2D::new(2 * DEFAULT_TILE_SUBPX, 2 * DEFAULT_TILE_SUBPX, 2048, 3072)
        .expect("body");

    bench_zero_alloc("step_body_zero_alloc", || {
        body.x = 2 * DEFAULT_TILE_SUBPX;
        body.y = 2 * DEFAULT_TILE_SUBPX;
        body.vx = 10_000;
        body.vy = 10_000;
        let out = step_body(
            black_box(&grid),
            black_box(&mut body),
            black_box(&cfg),
            black_box(KinematicInput {
                move_x: 1,
                jump_pressed: true,
                jump_held: true,
                ..KinematicInput::default()
            }),
        )
        .expect("step_body should succeed");
        black_box(out);
    })
}

fn check_step_topdown_body_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut grid = TileColliderGrid::new(32, 32, DEFAULT_TILE_SUBPX).expect("grid");
    grid.fill_rect(16, 0, 1, 32, TileSolidity::Solid)
        .expect("wall");

    let cfg = KinematicConfig::default();
    let mut body = KinematicBody2D::new(4 * DEFAULT_TILE_SUBPX, 4 * DEFAULT_TILE_SUBPX, 2048, 2048)
        .expect("body");

    bench_zero_alloc("step_topdown_body_zero_alloc", || {
        body.x = 4 * DEFAULT_TILE_SUBPX;
        body.y = 4 * DEFAULT_TILE_SUBPX;
        body.vx = 8_000;
        body.vy = 8_000;
        let out = step_topdown_body(
            black_box(&grid),
            black_box(&mut body),
            black_box(&cfg),
            black_box(KinematicInput {
                move_x: 1,
                move_y: 1,
                ..KinematicInput::default()
            }),
        )
        .expect("step_topdown_body should succeed");
        black_box(out);
    })
}

fn check_grid_mutate_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut grid = TileColliderGrid::new(32, 32, DEFAULT_TILE_SUBPX).expect("grid");
    bench_zero_alloc("grid_set_get_fill_zero_alloc", || {
        grid.fill(TileSolidity::Empty);
        grid.set_tile(5, 5, TileSolidity::Solid).expect("set");
        let t = grid.get_tile(5, 5).expect("get");
        black_box(t);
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
        ("module", Json::str("physics2d_kinematic")),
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
        "bench/platformer/step_body_zero_alloc",
        check_step_body_zero_alloc,
    );
    suite.add(
        "bench/topdown/step_topdown_body_zero_alloc",
        check_step_topdown_body_zero_alloc,
    );
    suite.add(
        "bench/grid/set_get_fill_zero_alloc",
        check_grid_mutate_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
