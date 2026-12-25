//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `lighting2d-visibility`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s
//! `CountingAllocator`:
//! - zero heap allocation in `compute_fov` (open & checkerboard grids up to `MAX_FOV_RADIUS = 64`)
//! - zero heap allocation in `compute_lighting` (`Max` and `SaturatingAdd`, up to `128` sources)
//! - zero heap allocation in `compute_lighting` across `u32::MAX -> 1` generation stamp wrap
//! - zero heap allocation in `clear_visibility` and `reset_fog`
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
use lighting2d_visibility::{
    CellOpacity, LightCombineMode, LightSource, VisibilityGrid, MAX_FOV_RADIUS, MAX_LIGHT_RADIUS,
    MAX_LIGHT_SOURCES,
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

fn make_pillared_room() -> VisibilityGrid {
    let mut grid = VisibilityGrid::new(64, 64).unwrap();
    for y in 4..60 {
        for x in 4..60 {
            if x % 5 == 0 && y % 5 == 0 {
                grid.set_opacity(x, y, CellOpacity::Opaque).unwrap();
            }
        }
    }
    grid
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_compute_fov_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut grid = make_pillared_room();
    let mut toggle = false;

    bench_zero_alloc("compute_fov_64x64_zero_alloc", || {
        toggle = !toggle;
        let (ox, oy) = if toggle { (32, 32) } else { (33, 31) };
        grid.compute_fov(black_box(ox), black_box(oy), black_box(24))
            .expect("compute_fov");
    })
}

fn check_compute_fov_checkerboard_max_radius_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut grid = VisibilityGrid::new(130, 130).unwrap();
    for y in 0..130 {
        for x in 0..130 {
            if (x + y) % 2 == 1 {
                grid.set_opacity(x, y, CellOpacity::Opaque).unwrap();
            }
        }
    }

    bench_zero_alloc("compute_fov_checkerboard_r64_zero_alloc", || {
        grid.compute_fov(black_box(64), black_box(64), black_box(MAX_FOV_RADIUS))
            .expect("compute_fov");
    })
}

fn check_compute_lighting_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut grid = make_pillared_room();
    let mut lights = Vec::with_capacity(MAX_LIGHT_SOURCES);
    for i in 0..MAX_LIGHT_SOURCES {
        let x = ((i * 7) % 64) as i32;
        let y = ((i * 11) % 64) as i32;
        lights.push(LightSource::new(x, y, MAX_LIGHT_RADIUS.min(12), 200, 15));
    }

    bench_zero_alloc("compute_lighting_128_lights_zero_alloc", || {
        grid.compute_lighting(black_box(&lights), LightCombineMode::SaturatingAdd)
            .expect("compute_lighting");
    })
}

fn check_lighting_u32_wrap_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut grid = VisibilityGrid::with_initial_light_generation(32, 32, u32::MAX - 2).unwrap();
    let lights = [
        LightSource::new(8, 8, 8, 220, 20),
        LightSource::new(20, 20, 8, 180, 15),
    ];

    bench_zero_alloc("compute_lighting_u32_wrap_zero_alloc", || {
        grid.compute_lighting(black_box(&lights), LightCombineMode::Max)
            .expect("compute_lighting");
    })
}

fn check_fog_reset_and_clear_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut grid = make_pillared_room();
    grid.compute_fov(32, 32, 16).expect("seed fov");

    bench_zero_alloc("clear_visibility_and_reset_fog_zero_alloc", || {
        grid.clear_visibility();
        grid.reset_fog();
    })
}

fn check_state_digest_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut grid = make_pillared_room();
    grid.compute_fov(32, 32, 16).expect("fov");
    grid.compute_lighting(
        &[LightSource::new(32, 32, 12, 200, 12)],
        LightCombineMode::Max,
    )
    .expect("lighting");

    bench_zero_alloc("state_digest_zero_alloc", || {
        let digest = black_box(&grid).state_digest();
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
        ("module", Json::str("lighting2d_visibility")),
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
        "bench/visibility/compute_fov_64x64_zero_alloc",
        check_compute_fov_zero_alloc,
    );
    suite.add(
        "bench/visibility/compute_fov_checkerboard_r64_zero_alloc",
        check_compute_fov_checkerboard_max_radius_zero_alloc,
    );
    suite.add(
        "bench/lighting/compute_lighting_128_lights_zero_alloc",
        check_compute_lighting_zero_alloc,
    );
    suite.add(
        "bench/lighting/u32_wrap_zero_alloc",
        check_lighting_u32_wrap_zero_alloc,
    );
    suite.add(
        "bench/visibility/clear_and_reset_fog_zero_alloc",
        check_fog_reset_and_clear_zero_alloc,
    );
    suite.add(
        "bench/digest/state_digest_zero_alloc",
        check_state_digest_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
