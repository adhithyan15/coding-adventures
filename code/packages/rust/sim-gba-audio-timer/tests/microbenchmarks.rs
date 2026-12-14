//! Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `sim-gba-audio-timer`.
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s `CountingAllocator`:
//! - zero heap allocation in `GbaApu::reset` and `GbaTimers::reset`
//! - zero heap allocation in `GbaTimers::step_cycles` (cascading timers 0..=3)
//! - zero heap allocation in `GbaApu::step_and_decimate_into` (DirectSound + DMG 1-4 + decimation)
//! - zero heap allocation in `GbaApu::step_with_dma_into` + `PcmRingBuffer` push
//! - zero heap allocation in `GbaAudioTimerSystem::bridge_step_devices_and_audio`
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
use sim_gba_audio_timer::{
    DmaController, GbaApu, GbaAudioTimerSystem, GbaError, GbaMemoryBus, GbaTimers, PcmRingBuffer,
    CYCLES_PER_SCANLINE, REG_FIFO_A, REG_SOUND1CNT_H, REG_SOUND1CNT_X, REG_SOUNDCNT_H,
    REG_SOUNDCNT_L, REG_SOUNDCNT_X, REG_TM0CNT_L, REG_TM1CNT_L,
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

struct BenchRamBus {
    ram: Box<[u8]>,
}

impl BenchRamBus {
    fn new() -> Self {
        Self {
            ram: vec![0x3F_u8; 4096].into_boxed_slice(),
        }
    }
}

impl GbaMemoryBus for BenchRamBus {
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
        self.ram[idx..idx + 4].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_apu_and_timer_reset_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut apu = GbaApu::default_32khz();
    let mut timers = GbaTimers::new();
    bench_zero_alloc("apu_and_timer_reset_zero_alloc", || {
        black_box(&mut apu).reset();
        black_box(&mut timers).reset();
    })
}

fn check_timer_cascade_step_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut timers = GbaTimers::new();
    timers.write_u32(REG_TM0CNT_L, 0x00C0_FF00).expect("tm0");
    timers.write_u32(REG_TM1CNT_L, 0x00C4_FFFE).expect("tm1");
    bench_zero_alloc("timer_cascade_step_zero_alloc", || {
        let r = timers
            .step_cycles(black_box(CYCLES_PER_SCANLINE))
            .expect("timers step");
        black_box(r);
    })
}

fn check_apu_decimate_stereo_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut apu = GbaApu::new(48_000).expect("rate");
    let mut timers = GbaTimers::new();
    apu.write_u16(REG_SOUNDCNT_X, 1 << 7).expect("master");
    apu.write_u16(REG_SOUNDCNT_L, 0xFF77).expect("dmg cnt");
    apu.write_u16(REG_SOUNDCNT_H, (1 << 2) | (1 << 8) | (1 << 9) | 2)
        .expect("ds cnt");
    apu.write_u16(REG_SOUND1CNT_H, (2 << 6) | (12 << 8))
        .expect("ch1_h");
    apu.write_u16(REG_SOUND1CNT_X, (1 << 15) | 1024)
        .expect("ch1_x");
    timers.write_u32(REG_TM0CNT_L, 0x0080_FE00).expect("tm0");

    let mut out = [0_i16; 64];
    bench_zero_alloc("apu_decimate_stereo_zero_alloc", || {
        apu.fifo_a.push_word_mmio(0x1020_3040);
        let s = apu
            .step_and_decimate_into(
                &mut timers,
                black_box(CYCLES_PER_SCANLINE),
                black_box(&mut out),
            )
            .expect("decimate");
        black_box(s);
    })
}

fn check_dma_refill_and_ring_buffer_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut apu = GbaApu::new(32_768).expect("rate");
    let mut timers = GbaTimers::new();
    let mut dma = DmaController::new();
    let mut bus = BenchRamBus::new();
    let mut left_ring = PcmRingBuffer::<256>::empty();
    let mut right_ring = PcmRingBuffer::<256>::empty();

    apu.write_u16(REG_SOUNDCNT_X, 1 << 7).expect("master");
    apu.write_u16(REG_SOUNDCNT_H, (1 << 2) | (1 << 8) | (1 << 9))
        .expect("cnt_h");
    timers.write_u32(REG_TM0CNT_L, 0x0080_FE00).expect("tm0");
    dma.write_u32(0x0400_00BC, 0x0100).expect("sad");
    dma.write_u32(0x0400_00C0, REG_FIFO_A).expect("dad");
    dma.write_u16(0x0400_00C4, 0).expect("cnt_l");
    dma.write_u16(0x0400_00C6, (1 << 15) | (3 << 12) | (1 << 10) | (1 << 9))
        .expect("cnt_h");

    let mut out = [0_i16; 64];
    bench_zero_alloc("dma_refill_and_ring_buffer_zero_alloc", || {
        let s = apu
            .step_with_dma_into(
                &mut timers,
                &mut dma,
                &mut bus,
                black_box(CYCLES_PER_SCANLINE),
                &mut out,
            )
            .expect("step_with_dma");
        left_ring.clear();
        right_ring.clear();
        let r = apu
            .push_stereo_to_ring_buffers(
                &mut timers,
                black_box(512),
                &mut left_ring,
                &mut right_ring,
            )
            .expect("ring push");
        black_box((s, r));
    })
}

fn check_bridge_step_devices_and_audio_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut sys = GbaAudioTimerSystem::default_32khz();
    let mut cpu = Arm7TdmiSimulator::new();
    sys.bridge_write_u16(&mut cpu, REG_SOUNDCNT_X, 1 << 7)
        .expect("master");
    sys.bridge_write_u16(&mut cpu, REG_SOUNDCNT_H, (1 << 2) | (1 << 8) | (1 << 9))
        .expect("cnt_h");
    sys.bridge_write_u32(&mut cpu, 0x0400_00BC, 0x0100)
        .expect("sad");
    sys.bridge_write_u32(&mut cpu, 0x0400_00C0, REG_FIFO_A)
        .expect("dad");
    sys.bridge_write_u16(
        &mut cpu,
        0x0400_00C6,
        (1 << 15) | (3 << 12) | (1 << 10) | (1 << 9),
    )
    .expect("dma_h");
    sys.bridge_write_u32(&mut cpu, REG_TM0CNT_L, 0x00C0_FE00)
        .expect("tm0");

    let mut stereo = [0_i16; 64];
    bench_zero_alloc("bridge_step_devices_and_audio_zero_alloc", || {
        let res = sys
            .bridge_step_devices_and_audio(
                black_box(&mut cpu),
                black_box(CYCLES_PER_SCANLINE),
                black_box(&mut stereo),
            )
            .expect("bridge step");
        black_box(res);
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
        ("module", Json::str("sim_gba_audio_timer")),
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
        "bench/apu/reset_zero_alloc",
        check_apu_and_timer_reset_zero_alloc,
    );
    suite.add(
        "bench/timers/step_cascade_zero_alloc",
        check_timer_cascade_step_zero_alloc,
    );
    suite.add(
        "bench/apu/decimate_stereo_zero_alloc",
        check_apu_decimate_stereo_zero_alloc,
    );
    suite.add(
        "bench/apu/dma_refill_and_ring_buffer_zero_alloc",
        check_dma_refill_and_ring_buffer_zero_alloc,
    );
    suite.add(
        "bench/bridge/step_devices_and_audio_zero_alloc",
        check_bridge_step_devices_and_audio_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
