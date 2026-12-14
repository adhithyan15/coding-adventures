//! Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `sim-gameboy-apu-mbc`
//!
//! Validates with `test-bootstrap`'s counting global allocator:
//! - `max_alloc_bytes: Some(0)` for `apu_step_and_mix_stereo`,
//!   `apu_step_cycles_and_drain_ring`, `timer_step_cycles_and_mmio`,
//!   `cartridge_read_write_bank_switch`, `bus_step_cycles_and_mmio`,
//!   `bus_hard_reset`, and `bridge_console_zero_alloc`.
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
use sim_gameboy_apu_mbc::{
    bridge_console_read, bridge_console_write, bridge_dispatch_console_interrupt,
    bridge_sync_console_to_cpu, compute_header_checksum, GameBoyApu, GameBoyCartridge,
    GameBoyConsoleBus, GameBoyTimer, PcmRingBuffer, Z80Simulator, HEADER_CART_TYPE_ADDR,
    HEADER_CHECKSUM_ADDR, HEADER_RAM_SIZE_ADDR, HEADER_ROM_SIZE_ADDR, REG_DIV, REG_IE, REG_IF,
    REG_TAC, REG_TIMA, ROM_BANK_SIZE,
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

fn make_mbc5_cartridge() -> GameBoyCartridge {
    let mut rom = vec![0x42u8; 4 * ROM_BANK_SIZE];
    rom[HEADER_CART_TYPE_ADDR] = 0x1B;
    rom[HEADER_ROM_SIZE_ADDR] = 0x01; // 64 KiB (4 banks)
    rom[HEADER_RAM_SIZE_ADDR] = 0x03; // 32 KiB
    rom[HEADER_CHECKSUM_ADDR] = compute_header_checksum(&rom).expect("valid checksum");
    GameBoyCartridge::from_rom(&rom).expect("valid mbc5")
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_apu_step_and_mix_stereo_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut apu = GameBoyApu::new(48_000).expect("valid rate");
    let _ = apu.write_register(0xFF26, 0x80);
    let _ = apu.write_register(0xFF24, 0x77);
    let _ = apu.write_register(0xFF25, 0xFF);
    let _ = apu.write_register(0xFF12, 0xF0);
    let _ = apu.write_register(0xFF14, 0x84);
    let mut stereo = [0i16; 256];
    bench_zero_alloc("apu_step_and_mix_stereo_zero_alloc", || {
        let frames = apu.step_and_mix_stereo(black_box(1_024), &mut stereo);
        let _ = black_box(frames);
    })
}

fn check_apu_fifo_and_ring_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut apu = GameBoyApu::new(44_100).expect("valid rate");
    let _ = apu.write_register(0xFF26, 0x80);
    let mut ring = PcmRingBuffer::<256>::empty();
    bench_zero_alloc("apu_fifo_and_ring_zero_alloc", || {
        let _ = black_box(apu.step_cycles(black_box(512)));
        let _ = black_box(apu.drain_into_ring_buffer(&mut ring));
        ring.clear();
    })
}

fn check_timer_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut timer = GameBoyTimer::new();
    let _ = timer.write_register(REG_TAC, 0x05);
    bench_zero_alloc("timer_zero_alloc", || {
        let _ = black_box(timer.step_cycles(black_box(256)));
        let _ = black_box(timer.read_register(REG_TIMA));
        let _ = timer.write_register(REG_DIV, 0);
    })
}

fn check_cartridge_mbc_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut cart = make_mbc5_cartridge();
    let _ = cart.write_rom_control(0x0000, 0x0A);
    bench_zero_alloc("cartridge_mbc_zero_alloc", || {
        let _ = cart.write_rom_control(0x2000, black_box(2));
        let _ = black_box(cart.read_rom(black_box(0x4000)));
        let _ = cart.write_ram(0xA000, black_box(0x5A));
        let _ = black_box(cart.read_ram(0xA000));
    })
}

fn check_bus_step_and_reset_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut bus = GameBoyConsoleBus::new(make_mbc5_cartridge(), 44_100).expect("bus");
    bench_zero_alloc("bus_step_and_reset_zero_alloc", || {
        let _ = black_box(bus.step_cycles(black_box(456)));
        let _ = black_box(bus.bus_read(0xFF04));
        bus.hard_reset();
        black_box(&bus);
    })
}

fn check_bridge_console_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut bus = GameBoyConsoleBus::new(make_mbc5_cartridge(), 44_100).expect("bus");
    let mut cpu = Z80Simulator::new(65_536);
    cpu.regs.sp = 0xFFFE;
    cpu.mem.write_byte(usize::from(REG_IE), 0x07);
    bench_zero_alloc("bridge_console_zero_alloc", || {
        let _ = bridge_console_write(&mut bus, &mut cpu, black_box(0xC010), black_box(0x33));
        let _ = black_box(bridge_console_read(&bus, black_box(0xE010)));
        cpu.iff1 = true;
        cpu.mem.write_byte(usize::from(REG_IF), 0x04);
        bridge_sync_console_to_cpu(&mut bus, &mut cpu);
        let _ = black_box(bridge_dispatch_console_interrupt(&mut bus, &mut cpu));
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
        ("module", Json::str("sim_gameboy_apu_mbc")),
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
        "bench/apu_step_and_mix_stereo/zero_alloc",
        check_apu_step_and_mix_stereo_zero_alloc,
    );
    suite.add(
        "bench/apu_fifo_and_ring/zero_alloc",
        check_apu_fifo_and_ring_zero_alloc,
    );
    suite.add("bench/timer/zero_alloc", check_timer_zero_alloc);
    suite.add(
        "bench/cartridge_mbc/zero_alloc",
        check_cartridge_mbc_zero_alloc,
    );
    suite.add(
        "bench/bus_step_and_reset/zero_alloc",
        check_bus_step_and_reset_zero_alloc,
    );
    suite.add(
        "bench/bridge_console/zero_alloc",
        check_bridge_console_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
