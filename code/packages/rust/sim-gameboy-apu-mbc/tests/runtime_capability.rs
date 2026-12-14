//! # `VER08b` runtime capability conformance for `sim-gameboy-apu-mbc` (`RCG001`)
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Phase A (`prepare`) pre-allocates `GameBoyConsoleBus`, `Z80Simulator`,
//! `PcmRingBuffer<512>`, and stereo scratch slices (< 1 MiB) before arming the
//! seccomp-bpf sandbox.
//! Phase B executes strictly zero-allocation Warrant, APU, Timer, MBC, Bus, and
//! `bridge_cpu` primitives inside a pre-sized `Vec::with_capacity(16)`.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use sim_gameboy_apu_mbc::{
    advance_frame_sequencer_step, bridge_console_read, bridge_console_write,
    bridge_dispatch_console_interrupt, bridge_sync_console_to_cpu, compute_header_checksum,
    timer_prescaler_cycles, validate_cartridge_bounds, validate_sample_rate, validate_step_budget,
    ConsoleInterrupt, GameBoyCartridge, GameBoyConsoleBus, PcmRingBuffer, Z80Simulator,
    HEADER_CART_TYPE_ADDR, HEADER_CHECKSUM_ADDR, HEADER_RAM_SIZE_ADDR, HEADER_ROM_SIZE_ADDR,
    MAX_RAM_BYTES, MAX_ROM_BYTES, MIN_ROM_BYTES, REG_DIV, REG_IE, REG_IF, REG_TAC, REG_TIMA,
    REG_TMA, ROM_BANK_SIZE, VECTOR_TIMER,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    let mut rom = vec![0x33u8; 4 * ROM_BANK_SIZE];
    rom[HEADER_CART_TYPE_ADDR] = 0x10; // MBC3 + RTC + RAM + Battery
    rom[HEADER_ROM_SIZE_ADDR] = 0x01; // 64 KiB
    rom[HEADER_RAM_SIZE_ADDR] = 0x02; // 8 KiB
    rom[HEADER_CHECKSUM_ADDR] = compute_header_checksum(&rom).expect("valid checksum");
    let cart = GameBoyCartridge::from_rom(&rom).expect("valid cartridge");
    let mut bus = GameBoyConsoleBus::new(cart, 48_000).expect("valid bus");

    let mut cpu = Z80Simulator::new(65_536);
    cpu.regs.sp = 0xFFFE;
    cpu.mem.write_byte(usize::from(REG_IE), 0x07);

    let mut stereo_buf = [0i16; 256];
    let mut ring = PcmRingBuffer::<512>::empty();

    Box::new(move || {
        let mut checks = Vec::with_capacity(16);

        // 1. Top-level Warrant entry points
        checks.push(check(
            "validate_step_budget",
            validate_step_budget(70_224) == Ok(true),
        ));
        checks.push(check(
            "validate_sample_rate",
            validate_sample_rate(48_000) == Ok(true) && validate_sample_rate(7_999).is_err(),
        ));
        checks.push(check(
            "validate_cartridge_bounds",
            validate_cartridge_bounds(MIN_ROM_BYTES, 0) == Ok(true)
                && validate_cartridge_bounds(MAX_ROM_BYTES, MAX_RAM_BYTES) == Ok(true),
        ));
        checks.push(check(
            "advance_frame_sequencer_step",
            advance_frame_sequencer_step(7) == Ok(0),
        ));
        checks.push(check(
            "timer_prescaler_cycles",
            timer_prescaler_cycles(1) == Ok(16),
        ));

        // 2. Zero-alloc APU synthesis & stereo decimation
        let apu_setup_ok = bus.apu.write_register(0xFF26, 0x80).is_ok()
            && bus.apu.write_register(0xFF24, 0x77).is_ok()
            && bus.apu.write_register(0xFF25, 0xFF).is_ok()
            && bus.apu.write_register(0xFF12, 0xF0).is_ok()
            && bus.apu.write_register(0xFF14, 0x84).is_ok();
        let mix_ok = bus
            .apu
            .step_and_mix_stereo(1_024, &mut stereo_buf)
            .is_ok_and(|frames| frames > 0);
        checks.push(check("apu_zero_alloc_mix", apu_setup_ok && mix_ok));

        // 3. Zero-alloc Timer & DIV falling-edge tick
        let timer_ok = bus.timer.write_register(REG_TMA, 0x40).is_ok()
            && bus.timer.write_register(REG_TIMA, 0xFF).is_ok()
            && bus.timer.write_register(REG_TAC, 0x05).is_ok()
            && bus.timer.step_cycles(8).is_ok()
            && bus.timer.write_register(REG_DIV, 0).is_ok()
            && bus.timer.tima() == 0x40
            && bus.timer.take_timer_irq();
        checks.push(check("timer_falling_edge_and_irq", timer_ok));

        // 4. Zero-alloc Cartridge MBC3 + caller-clocked RTC
        bus.cartridge.rtc_advance_seconds(125);
        let rtc_ok = bus.cartridge.write_rom_control(0x0000, 0x0A).is_ok()
            && bus.cartridge.write_rom_control(0x2000, 0x02).is_ok()
            && bus.cartridge.read_rom(0x4000).is_ok()
            && bus.cartridge.write_ram(0xA000, 0x5A).is_ok()
            && bus.cartridge.read_ram(0xA000) == Ok(0x5A)
            && bus.cartridge.write_rom_control(0x6000, 0x00).is_ok()
            && bus.cartridge.write_rom_control(0x6000, 0x01).is_ok()
            && bus.cartridge.rtc_latched().minutes == 2
            && bus.cartridge.rtc_latched().seconds == 5;
        checks.push(check("cartridge_mbc3_and_rtc", rtc_ok));

        // 5. Zero-alloc ConsoleBus step, FIFO drain, and Z80 bridge (no Z80Simulator::step)
        let bus_ok = bus.step_cycles(512).is_ok()
            && bus.apu.drain_into_ring_buffer(&mut ring) > 0
            && bridge_console_write(&mut bus, &mut cpu, 0xC001, 0x99).is_ok()
            && bridge_console_read(&bus, 0xE001) == 0x99;
        checks.push(check("console_bus_and_ring", bus_ok));
        ring.clear();

        cpu.iff1 = true;
        cpu.pc = 0x0150;
        cpu.mem.write_byte(usize::from(REG_IF), 0x04);
        bridge_sync_console_to_cpu(&mut bus, &mut cpu);
        let irq = bridge_dispatch_console_interrupt(&mut bus, &mut cpu);
        checks.push(check(
            "bridge_dispatch_timer_irq",
            irq == Some(ConsoleInterrupt::Timer) && cpu.pc == VECTOR_TIMER,
        ));

        bus.hard_reset();
        checks.push(check("bus_hard_reset", bus.total_cycles() == 0));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/sim-gameboy-apu-mbc",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
