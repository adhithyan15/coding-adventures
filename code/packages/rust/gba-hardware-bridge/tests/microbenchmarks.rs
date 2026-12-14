//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `gba-hardware-bridge`
//!
//! Validates zero heap allocation on:
//! - MMIO, PRAM, VRAM, and OAM reads/writes,
//! - `sync_to_pipeline`,
//! - `render_frame_into` (`240x160`),
//! - `lower_frame_cells_into`,
//! - `hard_reset`,
//! - sabotage check: an intentional allocation fails `max_alloc_bytes: Some(0)`.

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
use gba_hardware_bridge::{
    new_bridge, PixelContainer, SpriteQuad, TileBatchCell, GBA_HEIGHT, GBA_WIDTH, MMIO_BASE,
    OAM_BASE, PRAM_BASE, REG_BG0CNT, REG_BG0HOFS, REG_DISPCNT, VRAM_BASE,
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
        max_batch_size: 100_000,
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
    let harness = BenchmarkHarness::new(fast_bench_config(16));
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

fn seed_bridge(bridge: &mut gba_hardware_bridge::GbaHardwareBridge) {
    let _ = bridge.mmio_write16(MMIO_BASE + REG_DISPCNT, 0x1140);
    let _ = bridge.mmio_write16(MMIO_BASE + REG_BG0CNT, 0x0801);
    let _ = bridge.pram_write16(PRAM_BASE, 0x0000);
    let _ = bridge.pram_write16(PRAM_BASE + 2, 0x001F);
    let _ = bridge.pram_write16(PRAM_BASE + 512 + 2, 0x03E0);
    let _ = bridge.write_vram_slice(32, &[0x11u8; 32]);
    let _ = bridge.vram_write16(VRAM_BASE + 0x4000, 0x0001);
    let _ = bridge.vram_write16(VRAM_BASE + 0x1_0020, 0x0001);
    let _ = bridge.oam_write16(OAM_BASE, 16);
    let _ = bridge.oam_write16(OAM_BASE + 2, 24);
    let _ = bridge.oam_write16(OAM_BASE + 4, 1);
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_mmio_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut bridge = new_bridge();
    let mut scroll = 0u16;
    bench_zero_alloc("mmio_bus_zero_alloc", || {
        scroll = (scroll + 1) & 0x01FF;
        let _ = bridge.mmio_write16(MMIO_BASE + REG_BG0HOFS, black_box(scroll));
        let _ = bridge.pram_write16(PRAM_BASE + 2, black_box(0x03E0));
        let _ = bridge.vram_write32(VRAM_BASE + 32, black_box(0x1111_1111));
        let _ = bridge.oam_write16(OAM_BASE, black_box(20));
        let r = bridge.mmio_read16(MMIO_BASE + REG_BG0HOFS);
        let _ = black_box(r);
    })
}

fn check_sync_pipeline_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut bridge = new_bridge();
    seed_bridge(&mut bridge);
    bench_zero_alloc("sync_to_pipeline_zero_alloc", || {
        let res = bridge.sync_to_pipeline();
        let _ = black_box(res);
    })
}

fn check_render_frame_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut bridge = new_bridge();
    seed_bridge(&mut bridge);
    let _ = bridge.sync_to_pipeline();
    let mut dst = PixelContainer::new(GBA_WIDTH, GBA_HEIGHT);
    bench_zero_alloc("render_frame_into_zero_alloc", || {
        let res = bridge.render_frame_into(&mut dst);
        let _ = black_box(res);
    })
}

fn check_lower_cells_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut bridge = new_bridge();
    seed_bridge(&mut bridge);
    let _ = bridge.sync_to_pipeline();
    let mut tile_buf = [TileBatchCell::new(0, 0, 0); 1024];
    let mut sprite_buf = [SpriteQuad::new(0, 0.0, 0.0, 0.0, 0.0); 128];
    bench_zero_alloc("lower_frame_cells_into_zero_alloc", || {
        let res = bridge.lower_frame_cells_into(&mut tile_buf, &mut sprite_buf);
        let _ = black_box(res);
    })
}

fn check_hard_reset_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut bridge = new_bridge();
    seed_bridge(&mut bridge);
    bench_zero_alloc("hard_reset_zero_alloc", || {
        bridge.hard_reset();
        black_box(bridge.keyinput_raw());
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
    let Ok(framing) = manifest::source_tree_framing(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
    ) else {
        return;
    };
    let doc = Json::obj([
        ("schema", Json::str("warrant-bench-evidence-v1")),
        ("module", Json::str("gba-hardware-bridge")),
        ("hw_instruction_counters", Json::str("not-live")),
        (
            "source_sha256",
            Json::str(coding_adventures_sha256::sha256_hex(&framing)),
        ),
        ("tests", Json::Arr(tests)),
    ]);
    let _ = manifest::write(&path, &doc);
}

fn main() {
    let mut suite = Suite::new();

    suite.add(
        "bench/alloc/counting_allocator_is_live",
        check_counting_allocator_is_live,
    );
    suite.add("bench/mmio/zero_alloc", check_mmio_zero_alloc);
    suite.add(
        "bench/sync_pipeline/zero_alloc",
        check_sync_pipeline_zero_alloc,
    );
    suite.add(
        "bench/render_frame/zero_alloc",
        check_render_frame_zero_alloc,
    );
    suite.add("bench/lower_cells/zero_alloc", check_lower_cells_zero_alloc);
    suite.add("bench/hard_reset/zero_alloc", check_hard_reset_zero_alloc);
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
