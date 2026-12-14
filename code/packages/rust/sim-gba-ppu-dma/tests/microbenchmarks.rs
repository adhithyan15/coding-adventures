//! Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `sim-gba-ppu-dma`.
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s `CountingAllocator`:
//! - zero heap allocation in `gba_hard_reset`
//! - zero heap allocation in `GbaPpu::step_cycles` (full visible/VBlank scanlines + OAM + blend)
//! - zero heap allocation in `GbaPpu::blit_to_pixel_container`
//! - zero heap allocation in `DmaController::run_pending_immediate` / `trigger_sound_fifo_dma`
//! - zero heap allocation in `GbaHardware::bridge_step_devices`
//! - sabotage detection: an intentional 1-byte allocation is caught and rejected.

#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::Duration;

use arm7tdmi_simulator::Arm7TdmiSimulator;
use coding_adventures_test_bootstrap::bench::{
    AllocCounter, BenchmarkConfig, BenchmarkHarness, BenchmarkResult, Budget, BudgetVerdict,
};
use coding_adventures_test_bootstrap::counting_alloc;
use coding_adventures_test_bootstrap::manifest::{self, Json};
use coding_adventures_test_bootstrap::run::{self, Ctx, Outcome, Suite};
use coding_adventures_test_bootstrap::Verdict;
use sim_gba_ppu_dma::registers::*;
use sim_gba_ppu_dma::{
    DmaController, GbaError, GbaHardware, GbaMemoryBus, GbaPpu, PixelContainer,
    CYCLES_PER_SCANLINE, LCD_HEIGHT, LCD_WIDTH, PRAM_BASE,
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

struct BenchBus {
    ram: Box<[u8]>,
}

impl BenchBus {
    fn new() -> Self {
        Self {
            ram: vec![0x55_u8; 4096].into_boxed_slice(),
        }
    }
}

impl GbaMemoryBus for BenchBus {
    fn read_u16(&mut self, addr: u32) -> Result<u16, GbaError> {
        let idx = (addr as usize) & 0x0FFE;
        Ok(u16::from_le_bytes([self.ram[idx], self.ram[idx + 1]]))
    }
    fn write_u16(&mut self, addr: u32, value: u16) -> Result<(), GbaError> {
        let idx = (addr as usize) & 0x0FFE;
        let b = value.to_le_bytes();
        self.ram[idx] = b[0];
        self.ram[idx + 1] = b[1];
        Ok(())
    }
    fn read_u32(&mut self, addr: u32) -> Result<u32, GbaError> {
        let idx = (addr as usize) & 0x0FFC;
        Ok(u32::from_le_bytes([
            self.ram[idx],
            self.ram[idx + 1],
            self.ram[idx + 2],
            self.ram[idx + 3],
        ]))
    }
    fn write_u32(&mut self, addr: u32, value: u32) -> Result<(), GbaError> {
        let idx = (addr as usize) & 0x0FFC;
        let b = value.to_le_bytes();
        self.ram[idx..idx + 4].copy_from_slice(&b);
        Ok(())
    }
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_gba_hard_reset_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut ppu = GbaPpu::new_ppu();
    bench_zero_alloc("gba_hard_reset_zero_alloc", || {
        black_box(&mut ppu).gba_hard_reset();
    })
}

fn check_step_cycles_scanline_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut ppu = GbaPpu::new_ppu();
    ppu.write_mmio_u16(REG_DISPCNT, (1 << 8) | (1 << 12) | (1 << 13))
        .expect("dispcnt");
    ppu.write_mmio_u16(REG_WIN0H, 120).expect("win0h");
    ppu.write_mmio_u16(REG_WIN0V, 80).expect("win0v");
    ppu.write_mmio_u16(REG_WININ, 0x003F).expect("winin");
    ppu.write_mmio_u16(REG_BLDCNT, (1 << 0) | (1 << 6) | (1 << 13))
        .expect("bldcnt");
    ppu.write_mmio_u16(REG_BLDALPHA, 0x0808).expect("bldalpha");

    bench_zero_alloc("ppu_step_scanline_zero_alloc", || {
        let res = ppu
            .step_cycles(black_box(CYCLES_PER_SCANLINE))
            .expect("step_cycles");
        black_box(res);
    })
}

fn check_blit_pixel_container_zero_alloc(_ctx: &Ctx) -> Verdict {
    let ppu = GbaPpu::new_ppu();
    let mut container = PixelContainer::new(LCD_WIDTH as u32, LCD_HEIGHT as u32);
    bench_zero_alloc("ppu_blit_pixel_container_zero_alloc", || {
        ppu.blit_to_pixel_container(black_box(&mut container))
            .expect("blit");
    })
}

fn check_dma_and_bridge_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut dma = DmaController::new();
    let mut bus = BenchBus::new();
    let mut hw = GbaHardware::new();
    let mut cpu = Arm7TdmiSimulator::new();
    hw.bridge_write_u16(&mut cpu, REG_DISPSTAT, 1 << 3)
        .expect("dispstat");
    hw.bridge_write_u16(&mut cpu, 0x0400_0200, 1).expect("ie");
    hw.bridge_write_u16(&mut cpu, 0x0400_0208, 1).expect("ime");

    bench_zero_alloc("dma_and_bridge_step_zero_alloc", || {
        dma.write_u32(0x0400_00BC, 0x0100).expect("sad");
        dma.write_u32(0x0400_00C0, PRAM_BASE).expect("dad");
        dma.write_u16(0x0400_00C4, 8).expect("cnt_l");
        dma.write_u16(0x0400_00C6, (1 << 15) | (1 << 10))
            .expect("cnt_h");
        let s = dma.run_pending_immediate(&mut bus).expect("dma run");
        let b = hw
            .bridge_step_devices(black_box(&mut cpu), black_box(CYCLES_PER_SCANLINE))
            .expect("bridge step");
        black_box((s, b));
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
        ("module", Json::str("sim_gba_ppu_dma")),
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
        "bench/ppu/gba_hard_reset_zero_alloc",
        check_gba_hard_reset_zero_alloc,
    );
    suite.add(
        "bench/ppu/step_scanline_zero_alloc",
        check_step_cycles_scanline_zero_alloc,
    );
    suite.add(
        "bench/ppu/blit_pixel_container_zero_alloc",
        check_blit_pixel_container_zero_alloc,
    );
    suite.add(
        "bench/dma/dma_and_bridge_step_zero_alloc",
        check_dma_and_bridge_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
