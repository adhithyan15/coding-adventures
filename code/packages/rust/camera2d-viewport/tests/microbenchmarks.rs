//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `camera2d-viewport`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s `CountingAllocator`:
//! - zero heap allocation in `Camera2D::step`
//! - zero heap allocation in `Camera2D::parallax_scroll_px`
//! - zero heap allocation in `Camera2D::visible_tile_range`
//! - zero heap allocation in `Camera2D::world_to_screen_px`
//! - sabotage detection: an intentional 1-byte allocation is caught and rejected.

#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::Duration;

use camera2d_viewport::{
    px_to_subpx, Camera2D, CameraConfig, ParallaxLayer, ViewportRect, WorldBounds,
};
use coding_adventures_test_bootstrap::bench::{
    AllocCounter, BenchmarkConfig, BenchmarkHarness, BenchmarkResult, Budget, BudgetVerdict,
};
use coding_adventures_test_bootstrap::counting_alloc;
use coding_adventures_test_bootstrap::manifest::{self, Json};
use coding_adventures_test_bootstrap::run::{self, Ctx, Outcome, Suite};
use coding_adventures_test_bootstrap::Verdict;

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

fn sample_camera() -> Camera2D {
    let vp = ViewportRect::new(320, 240).expect("viewport");
    let bounds = WorldBounds::from_pixels(0, 0, 4096, 2048).expect("bounds");
    let cfg = CameraConfig::new(
        vp,
        bounds,
        px_to_subpx(32).expect("dz_w"),
        px_to_subpx(24).expect("dz_h"),
        px_to_subpx(48).expect("la_x"),
        px_to_subpx(16).expect("la_y"),
        1,
        8,
        12,
        256,
    )
    .expect("cfg");
    let mut cam = Camera2D::new(cfg, 0xCAFE_BABE_1234_5678).expect("cam");
    cam.snap_to_target(px_to_subpx(500).expect("tx"), px_to_subpx(400).expect("ty"));
    cam.add_trauma(40_000);
    cam
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_step_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut cam = sample_camera();
    let mut tx = px_to_subpx(500).expect("tx");
    let mut ty = px_to_subpx(400).expect("ty");
    let mut tick = 0_u32;

    bench_zero_alloc("camera_step_zero_alloc", || {
        tick = tick.wrapping_add(1);
        if tick.is_multiple_of(128) {
            cam.add_trauma(10_000);
        }
        tx = tx.wrapping_add(64);
        ty = ty.wrapping_add(32);
        cam.step(black_box(tx), black_box(ty), 1, 0);
        black_box(cam.pixel_origin());
    })
}

fn check_parallax_scroll_zero_alloc(_ctx: &Ctx) -> Verdict {
    let cam = sample_camera();
    let layer = ParallaxLayer::new(1, 3, 1, 4, 512, 256).expect("layer");

    bench_zero_alloc("parallax_scroll_px_zero_alloc", || {
        let scroll = cam
            .parallax_scroll_px(black_box(&layer))
            .expect("parallax_scroll_px should succeed");
        black_box(scroll);
    })
}

fn check_visible_tile_range_zero_alloc(_ctx: &Ctx) -> Verdict {
    let cam = sample_camera();

    bench_zero_alloc("visible_tile_range_zero_alloc", || {
        let range = cam
            .visible_tile_range(black_box(16), black_box(16), 256, 128, 1)
            .expect("visible_tile_range should succeed");
        black_box(range);
    })
}

fn check_world_to_screen_zero_alloc(_ctx: &Ctx) -> Verdict {
    let cam = sample_camera();
    let mut wx = px_to_subpx(520).expect("wx");
    let wy = px_to_subpx(410).expect("wy");

    bench_zero_alloc("world_to_screen_px_zero_alloc", || {
        wx = wx.wrapping_add(17);
        let pt = cam.world_to_screen_px(black_box(wx), black_box(wy));
        black_box(pt);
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
        ("module", Json::str("camera2d_viewport")),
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
    suite.add("bench/camera/step_zero_alloc", check_step_zero_alloc);
    suite.add(
        "bench/camera/parallax_scroll_px_zero_alloc",
        check_parallax_scroll_zero_alloc,
    );
    suite.add(
        "bench/camera/visible_tile_range_zero_alloc",
        check_visible_tile_range_zero_alloc,
    );
    suite.add(
        "bench/camera/world_to_screen_px_zero_alloc",
        check_world_to_screen_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
