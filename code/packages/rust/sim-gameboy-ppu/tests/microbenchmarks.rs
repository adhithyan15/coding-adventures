//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `sim-gameboy-ppu`
//!
//! Validates with `test-bootstrap`'s counting global allocator:
//! - `max_alloc_bytes: Some(0)` for `ppu_step_cycles`, `ppu_step_frame`,
//!   `ppu_mmio_read`/`ppu_mmio_write`, `ppu_oam_dma`, `ppu_hard_reset`,
//!   `ppu_blit_to_container`, and the zero-alloc `bridge_cpu` operations.
//! - Sabotage detection: an intentional allocation is caught and rejected.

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
use sim_gameboy_ppu::{
    bridge_dispatch_interrupt, bridge_oam_dma_from_cpu, bridge_ppu_read, bridge_ppu_write,
    bridge_sync_ppu_to_cpu, DmgPalettePreset, GameBoyPpu, PixelContainer, Z80Simulator, LCD_HEIGHT,
    LCD_WIDTH, OAM_SIZE, REG_IE, REG_IF,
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
        warmup_iterations: 10,
        warmup_max_duration: Duration::from_millis(1),
        min_batch_duration: Duration::from_micros(10),
        max_batch_size: 100_000,
        sample_count: samples,
        seed: 0x9e37_79b9_7f4a_7c15,
    }
}

fn bench_zero_alloc(name: &str, f: impl FnMut()) -> Verdict {
    let harness = BenchmarkHarness::new(fast_bench_config(20));
    let budget = Budget {
        max_alloc_bytes: Some(0),
        ..Default::default()
    };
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

fn check_ppu_step_cycles_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut ppu = GameBoyPpu::new_ppu();
    bench_zero_alloc("ppu_step_cycles_zero_alloc", || {
        let out = ppu.ppu_step_cycles(black_box(456));
        let _ = black_box(out);
    })
}

fn check_ppu_step_frame_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut ppu = GameBoyPpu::new_ppu();
    let harness = BenchmarkHarness::new(fast_bench_config(5));
    let budget = Budget {
        max_alloc_bytes: Some(0),
        ..Default::default()
    };
    let alloc = AllocCounter::new();
    let res = harness.run_with_counter("ppu_step_frame_zero_alloc", &budget, &alloc, || {
        let out = ppu.ppu_step_frame();
        let _ = black_box(out);
    });
    if !zero_alloc_ok(&res) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "ppu_step_frame exceeded zero allocation budget",
        );
    }
    Verdict::Pass
}

fn check_ppu_mmio_and_dma_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut ppu = GameBoyPpu::new_ppu();
    let dma_src = [0x42u8; OAM_SIZE];
    bench_zero_alloc("ppu_mmio_and_dma_zero_alloc", || {
        let _ = ppu.ppu_mmio_write(black_box(0xFF47), black_box(0xE4));
        let _ = black_box(ppu.ppu_mmio_read(black_box(0xFF41)));
        let _ = black_box(ppu.ppu_oam_dma(black_box(0xC0), black_box(&dma_src)));
    })
}

fn check_ppu_hard_reset_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut ppu = GameBoyPpu::new_ppu();
    bench_zero_alloc("ppu_hard_reset_zero_alloc", || {
        ppu.ppu_hard_reset();
        black_box(&ppu);
    })
}

fn check_ppu_blit_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut ppu = GameBoyPpu::new_ppu();
    let _ = ppu.ppu_step_frame();
    let mut dst = PixelContainer::new(u32::from(LCD_WIDTH), u32::from(LCD_HEIGHT));
    bench_zero_alloc("ppu_blit_to_container_zero_alloc", || {
        let n = ppu.ppu_blit_to_container(black_box(DmgPalettePreset::DmgGreen), &mut dst);
        let _ = black_box(n);
    })
}

fn check_bridge_cpu_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut ppu = GameBoyPpu::new_ppu();
    let mut cpu = Z80Simulator::new(65536);
    cpu.regs.sp = 0xFFFE;
    cpu.mem.write_byte(usize::from(REG_IE), 0x03);
    bench_zero_alloc("bridge_cpu_zero_alloc", || {
        let _ = bridge_ppu_write(&mut ppu, &mut cpu, black_box(0xFF47), black_box(0xE4));
        let _ = black_box(bridge_ppu_read(&ppu, &cpu, black_box(0xFF41)));
        let _ = bridge_oam_dma_from_cpu(&mut ppu, &mut cpu, black_box(0xC0));
        cpu.iff1 = true;
        cpu.mem.write_byte(usize::from(REG_IF), 0x01);
        bridge_sync_ppu_to_cpu(&mut ppu, &mut cpu);
        let _ = black_box(bridge_dispatch_interrupt(&mut cpu));
    })
}

fn check_sabotage_allocation_detected(_ctx: &Ctx) -> Verdict {
    let harness = BenchmarkHarness::new(fast_bench_config(5));
    let budget = Budget {
        max_alloc_bytes: Some(0),
        ..Default::default()
    };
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
        ("module", Json::str("sim_gameboy_ppu")),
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
        "bench/ppu_step_cycles/zero_alloc",
        check_ppu_step_cycles_zero_alloc,
    );
    suite.add(
        "bench/ppu_step_frame/zero_alloc",
        check_ppu_step_frame_zero_alloc,
    );
    suite.add(
        "bench/ppu_mmio_and_dma/zero_alloc",
        check_ppu_mmio_and_dma_zero_alloc,
    );
    suite.add(
        "bench/ppu_hard_reset/zero_alloc",
        check_ppu_hard_reset_zero_alloc,
    );
    suite.add(
        "bench/ppu_blit_to_container/zero_alloc",
        check_ppu_blit_zero_alloc,
    );
    suite.add("bench/bridge_cpu/zero_alloc", check_bridge_cpu_zero_alloc);
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
