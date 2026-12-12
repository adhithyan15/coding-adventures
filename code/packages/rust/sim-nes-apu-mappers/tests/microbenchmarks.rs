//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `sim-nes-apu-mappers`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s counting
//! global allocator (`max_alloc_bytes: Some(0)`):
//! - `Apu2A03::apu_step_cycles` / `apu_mmio_write` / `apu_mmio_read`
//! - `Apu2A03::apu_render_i16` / `apu_render_f32` (zero-alloc downsampling)
//! - `Cartridge` CPU reads/writes, CHR reads/writes, and MMC3 A12 scanline IRQ
//! - `NesConsoleBus` bus MMIO, cycle stepping, audio rendering, and NMI/IRQ dispatch
//! - `audio_mixer_realtime` ring buffer push & mixing integration
//! - Sabotage detection: intentional 1-byte allocation fails budget

#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::Duration;

use audio_mixer_realtime::{PcmRingBuffer, RealtimeMixerState, UNITY_GAIN_Q16};
use coding_adventures_test_bootstrap::bench::{
    AllocCounter, BenchmarkConfig, BenchmarkHarness, BenchmarkResult, Budget, BudgetVerdict,
};
use coding_adventures_test_bootstrap::counting_alloc;
use coding_adventures_test_bootstrap::manifest::{self, Json};
use coding_adventures_test_bootstrap::run::{self, Ctx, Outcome, Suite};
use coding_adventures_test_bootstrap::Verdict;
use sim_nes_apu_mappers::{
    build_ines_rom, mix_2a03_nonlinear, mix_apu_with_realtime_mixer,
    push_apu_samples_to_ring_buffer, Apu2A03, Cartridge, NesConsoleBus, NullDmcReader,
    SliceDmcReader,
};
use sim_nes_ppu::{ChrBus, MirroringMode};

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

fn check_apu_tick_and_mmio_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut apu = Apu2A03::new_apu(44_100).expect("apu");
    let dmc_data = [0xAAu8; 256];
    let mut reader = SliceDmcReader::new(&dmc_data, 0xC000);
    apu.apu_mmio_write(0x4015, 0x1F);
    apu.apu_mmio_write(0x4000, 0xBF);
    apu.apu_mmio_write(0x4002, 0x40);
    apu.apu_mmio_write(0x4003, 0x08);
    apu.apu_mmio_write(0x4010, 0x4F);
    apu.apu_mmio_write(0x4012, 0x00);
    apu.apu_mmio_write(0x4013, 0x04);
    apu.apu_mmio_write(0x4015, 0x1F);

    bench_zero_alloc(
        "apu_step_and_mmio_zero_alloc",
        fast_bench_config(10),
        || {
            apu.apu_mmio_write(black_box(0x4002), black_box(0x42));
            let status = apu.apu_mmio_read(black_box(0x4015));
            let rep = apu
                .apu_step_cycles(black_box(256), &mut reader)
                .expect("step");
            let mix = mix_2a03_nonlinear(
                apu.pulse1().output(),
                apu.pulse2().output(),
                apu.triangle().output(),
                apu.noise().output(),
                apu.dmc().output(),
            );
            black_box((status, rep, mix));
        },
    )
}

fn check_apu_downsample_and_mixer_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut apu = Apu2A03::new_apu(44_100).expect("apu");
    apu.apu_mmio_write(0x4015, 0x0F);
    apu.apu_mmio_write(0x4000, 0xBF);
    apu.apu_mmio_write(0x4002, 0x55);
    apu.apu_mmio_write(0x4003, 0x10);
    let mut reader = NullDmcReader;
    let mut i16_buf = [0i16; 1024];
    let mut f32_buf = [0.0f32; 1024];
    let mut ring = PcmRingBuffer::<2048>::empty();
    let mut mixer = RealtimeMixerState::new(44_100).expect("mixer");
    let mut mixed_out = [0i16; 256];

    let v1 = bench_zero_alloc("apu_render_i16_zero_alloc", fast_bench_config(8), || {
        let rep = apu
            .apu_render_i16(black_box(2_000), &mut reader, &mut i16_buf)
            .expect("render i16");
        ring.clear();
        let pushed = push_apu_samples_to_ring_buffer(&i16_buf[..rep.samples_written], &mut ring)
            .expect("ring push");
        let sources: [&[i16]; 1] = [&i16_buf[..rep.samples_written]];
        let _ = mixer.allocate_voice(1, 0, UNITY_GAIN_Q16, false);
        let out_n = mix_apu_with_realtime_mixer(&mut mixer, &sources, &mut mixed_out)
            .expect("realtime mix");
        black_box((rep, pushed, out_n));
    });
    if !matches!(v1, Verdict::Pass) {
        return v1;
    }

    bench_zero_alloc("apu_render_f32_zero_alloc", fast_bench_config(8), || {
        let rep = apu
            .apu_render_f32(black_box(2_000), &mut reader, &mut f32_buf)
            .expect("render f32");
        black_box(rep);
    })
}

fn check_mappers_and_a12_irq_zero_alloc(_ctx: &Ctx) -> Verdict {
    let prg = vec![0xEAu8; 64 * 1024];
    let chr = vec![0x33u8; 32 * 1024];
    let rom = build_ines_rom(4, MirroringMode::Vertical, false, &prg, &chr).expect("ines");
    let mut cart = Cartridge::from_ines_bytes(&rom).expect("mmc3");
    let mut dot_counter = 100u64;

    bench_zero_alloc(
        "mmc3_banking_and_a12_zero_alloc",
        fast_bench_config(10),
        || {
            cart.cpu_write(black_box(0x8000), black_box(0x06));
            cart.cpu_write(black_box(0x8001), black_box(0x02));
            cart.cpu_write(black_box(0xC000), black_box(0x02));
            cart.cpu_write(black_box(0xC001), black_box(0x00));
            cart.cpu_write(black_box(0xE001), black_box(0x01));
            dot_counter = dot_counter.wrapping_add(20);
            cart.on_a12_rising_edge(dot_counter);
            let p = cart.cpu_read(black_box(0x8005));
            let c = cart.chr_read(black_box(0x1005));
            let irq = cart.irq_pending();
            black_box((p, c, irq));
        },
    )
}

fn check_console_bus_zero_alloc(_ctx: &Ctx) -> Verdict {
    let prg = vec![0xEAu8; 32 * 1024];
    let chr = vec![0x11u8; 8 * 1024];
    let rom = build_ines_rom(0, MirroringMode::Horizontal, false, &prg, &chr).expect("ines");
    let cart = Cartridge::from_ines_bytes(&rom).expect("nrom");
    let mut bus = NesConsoleBus::new(cart, 44_100).expect("bus");
    let mut out = [0i16; 256];

    bench_zero_alloc(
        "console_bus_step_render_zero_alloc",
        fast_bench_config(6),
        || {
            bus.bus_cpu_write(black_box(0x0010), black_box(0x7F));
            let r = bus.bus_cpu_read(black_box(0x0810));
            let step = bus.bus_step_cpu_cycles(black_box(200)).expect("bus step");
            let audio = bus
                .bus_render_audio_i16(black_box(500), &mut out)
                .expect("bus render");
            black_box((r, step, audio));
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
        ("module", Json::str("sim_nes_apu_mappers")),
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
        "bench/apu_step_mmio/zero_alloc",
        check_apu_tick_and_mmio_zero_alloc,
    );
    suite.add(
        "bench/apu_downsample_mix/zero_alloc",
        check_apu_downsample_and_mixer_zero_alloc,
    );
    suite.add(
        "bench/mappers_a12_irq/zero_alloc",
        check_mappers_and_a12_irq_zero_alloc,
    );
    suite.add("bench/console_bus/zero_alloc", check_console_bus_zero_alloc);
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
