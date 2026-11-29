//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `sim-nes-ppu`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s counting
//! global allocator (`max_alloc_bytes: Some(0)`):
//! - `Ppu2C02::ppu_step_dots` (dot & scanline stepping)
//! - `Ppu2C02::ppu_step_frame` (full 262-scanline NTSC frame)
//! - `Ppu2C02::ppu_mmio_read` / `ppu_mmio_write`
//! - `Ppu2C02::ppu_oam_dma`
//! - `Ppu2C02::ppu_blit_to_container` / `ppu_blit_to_rgba_slice`
//! - `bridge_6502` zero-alloc MMIO, DMA, and NMI vector dispatch
//! - Sabotage detection: intentional 1-byte allocation fails budget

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
use mos6502_simulator::Mos6502Simulator;
use palette_indexed::PixelContainer;
use sim_nes_ppu::bridge_6502::{
    bridge_oam_dma_from_cpu, bridge_ppu_read, bridge_ppu_write, bridge_trigger_nmi,
};
use sim_nes_ppu::{FlatChrRam, MirroringMode, Ppu2C02, FRAME_RGBA_BYTES};

const FID_BENCH_FAIL: &str = "property-counterexample";

coding_adventures_test_bootstrap::install_counting_allocator!();

fn zero_alloc_ok(result: &BenchmarkResult) -> bool {
    result.budget_verdict.is_acceptable()
        && result.alloc_bytes_per_iter == Some(0.0)
        && !result.unchecked_hard_budgets.contains(&"alloc_bytes")
}

fn fast_bench_config(samples: usize) -> BenchmarkConfig {
    BenchmarkConfig {
        warmup_iterations: 4,
        warmup_max_duration: Duration::from_millis(2),
        min_batch_duration: Duration::from_micros(20),
        max_batch_size: 1_000,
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

fn bench_zero_alloc(name: &str, config: BenchmarkConfig, f: impl FnMut()) -> Verdict {
    let harness = BenchmarkHarness::new(config);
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

fn check_ppu_step_dots_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut ppu = Box::new(Ppu2C02::new_ppu(MirroringMode::Horizontal));
    let mut chr = FlatChrRam::new_chr_ram();
    ppu.ppu_mmio_write(0x2001, 0x1E, &mut chr);
    bench_zero_alloc(
        "ppu_step_scanline_zero_alloc",
        fast_bench_config(10),
        || {
            let r = ppu
                .ppu_step_dots(black_box(341), &mut chr)
                .expect("scanline step should succeed");
            black_box(r);
        },
    )
}

fn check_ppu_step_frame_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut ppu = Box::new(Ppu2C02::new_ppu(MirroringMode::Horizontal));
    let mut chr = FlatChrRam::new_chr_ram();
    ppu.ppu_mmio_write(0x2001, 0x1E, &mut chr);
    let cfg = BenchmarkConfig {
        warmup_iterations: 1,
        warmup_max_duration: Duration::from_millis(5),
        min_batch_duration: Duration::from_micros(50),
        max_batch_size: 4,
        sample_count: 5,
        seed: 0x1234_5678,
    };
    bench_zero_alloc("ppu_step_frame_zero_alloc", cfg, || {
        let r = ppu
            .ppu_step_frame(&mut chr)
            .expect("frame step should succeed");
        black_box(r);
    })
}

fn check_mmio_and_dma_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut ppu = Ppu2C02::new_ppu(MirroringMode::Vertical);
    let mut chr = FlatChrRam::new_chr_ram();
    let page = [0xA5u8; 256];
    let v1 = bench_zero_alloc("ppu_mmio_dma_zero_alloc", fast_bench_config(10), || {
        ppu.ppu_mmio_write(black_box(0x2006), black_box(0x20), &mut chr);
        ppu.ppu_mmio_write(black_box(0x2006), black_box(0x00), &mut chr);
        ppu.ppu_mmio_write(black_box(0x2007), black_box(0x12), &mut chr);
        let status = ppu.ppu_mmio_read(black_box(0x2002), &mut chr);
        let dma = ppu
            .ppu_oam_dma(black_box(&page), false)
            .expect("dma should succeed");
        black_box((status, dma));
    });
    if !matches!(v1, Verdict::Pass) {
        return v1;
    }
    bench_zero_alloc("ppu_hard_reset_zero_alloc", fast_bench_config(10), || {
        ppu.ppu_hard_reset();
        black_box(ppu.ppu_scanline());
    })
}

fn check_blit_zero_alloc(_ctx: &Ctx) -> Verdict {
    let ppu = Box::new(Ppu2C02::new_ppu(MirroringMode::Horizontal));
    let mut container = PixelContainer::new(256, 240);
    let mut rgba_slice = vec![0u8; FRAME_RGBA_BYTES];
    let v1 = bench_zero_alloc(
        "ppu_blit_to_container_zero_alloc",
        fast_bench_config(5),
        || {
            ppu.ppu_blit_to_container(&mut container)
                .expect("container blit should succeed");
            black_box(&container.data);
        },
    );
    if !matches!(v1, Verdict::Pass) {
        return v1;
    }
    bench_zero_alloc(
        "ppu_blit_to_rgba_slice_zero_alloc",
        fast_bench_config(5),
        || {
            let n = ppu
                .ppu_blit_to_rgba_slice(&mut rgba_slice)
                .expect("rgba blit should succeed");
            black_box(n);
        },
    )
}

fn check_bridge_primitives_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut ppu = Box::new(Ppu2C02::new_ppu(MirroringMode::Horizontal));
    let mut chr = FlatChrRam::new_chr_ram();
    let mut sim = Mos6502Simulator::new(65_536);
    sim.mem.write_byte(0xFFFA, 0x00);
    sim.mem.write_byte(0xFFFB, 0x04);
    bench_zero_alloc(
        "bridge_primitives_zero_alloc",
        fast_bench_config(10),
        || {
            bridge_ppu_write(&mut ppu, &mut chr, 0x2000, 0x80).expect("write");
            let v = bridge_ppu_read(&mut ppu, &mut chr, 0x2002).expect("read");
            let stall = bridge_oam_dma_from_cpu(&mut ppu, &sim, 0x02, true).expect("dma");
            sim.s = 0xFD;
            sim.pc = 0x0300;
            let vec = bridge_trigger_nmi(&mut sim).expect("nmi");
            black_box((v, stall, vec));
        },
    )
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
        ("module", Json::str("sim_nes_ppu")),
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
        "bench/ppu_step_dots/zero_alloc",
        check_ppu_step_dots_zero_alloc,
    );
    suite.add(
        "bench/ppu_step_frame/zero_alloc",
        check_ppu_step_frame_zero_alloc,
    );
    suite.add("bench/mmio_dma/zero_alloc", check_mmio_and_dma_zero_alloc);
    suite.add("bench/blit/zero_alloc", check_blit_zero_alloc);
    suite.add(
        "bench/bridge_primitives/zero_alloc",
        check_bridge_primitives_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
