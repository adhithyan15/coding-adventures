//! # `VER08b` Runtime Capability Conformance for `sim-nes-apu-mappers`
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure
//! computation). This test exercises the full zero-allocation public API
//! inside a sandboxed process (seccomp-bpf + Landlock + strace on Linux when
//! `RCG_STRICT=1`), keeping all Phase A buffers `< 1 MiB`.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use audio_mixer_realtime::PcmRingBuffer;
use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use sim_nes_apu_mappers::{
    advance_dmc_address, build_ines_rom, mix_2a03_nonlinear, parse_ines_header, parse_ines_rom,
    push_apu_samples_to_ring_buffer, step_frame_counter_mode, validate_apu_step_budget,
    validate_ines_header_counts, validate_sample_rate, Apu2A03, Cartridge, NesConsoleBus,
    NullDmcReader,
};
use sim_nes_ppu::{ChrBus, MirroringMode};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    // Pre-allocate small (< 1 MiB) Phase A buffers so Phase B triggers zero syscalls.
    let prg = vec![0xEAu8; 32 * 1024]; // 32 KiB
    let chr = vec![0x55u8; 16 * 1024]; // 16 KiB
    let rom_bytes = build_ines_rom(4, MirroringMode::Horizontal, false, &prg, &chr)
        .expect("build test MMC3 iNES");
    let _phase_a_rom = parse_ines_rom(&rom_bytes).expect("parse MMC3 ROM in Phase A");
    let cart = Cartridge::from_ines_bytes(&rom_bytes).expect("parse MMC3 cart");
    let mut bus = NesConsoleBus::new(cart, 44_100).expect("console bus");
    let mut apu = Apu2A03::new_apu(44_100).expect("apu");
    let mut pcm_out = [0i16; 1024];
    let mut ring = PcmRingBuffer::<2048>::empty();

    Box::new(move || {
        let mut checks = Vec::with_capacity(8);

        checks.push(check(
            "warrant validation ops succeed",
            validate_apu_step_budget(29_780) == Ok(true)
                && validate_sample_rate(44_100) == Ok(true)
                && validate_ines_header_counts(2, 2, 4) == Ok(true)
                && advance_dmc_address(0xFFFF) == Ok(0x8000)
                && step_frame_counter_mode(3, false) == Ok(0),
        ));

        let mixed_zero = mix_2a03_nonlinear(0, 0, 0, 0, 0);
        let mixed_active = mix_2a03_nonlinear(12, 8, 10, 6, 40);
        checks.push(check(
            "non-linear 2A03 mixer is finite and zero-guarded",
            mixed_zero == 0.0 && mixed_active.is_finite() && mixed_active > 0.0,
        ));

        let mut reader = NullDmcReader;
        apu.apu_mmio_write(0x4015, 0x0F);
        apu.apu_mmio_write(0x4000, 0xBF);
        apu.apu_mmio_write(0x4002, 0x50);
        apu.apu_mmio_write(0x4003, 0x08);
        let render = apu.apu_render_i16(29_780, &mut reader, &mut pcm_out);
        let ring_res = render.as_ref().ok().and_then(|r| {
            push_apu_samples_to_ring_buffer(&pcm_out[..r.samples_written], &mut ring).ok()
        });
        checks.push(check(
            "APU render_i16 and ring-buffer push succeed zero-alloc",
            render.is_ok() && ring_res.is_some(),
        ));

        let parsed_hdr = parse_ines_header(&rom_bytes);
        checks.push(check(
            "iNES header parser validates MMC3 ROM zero-alloc",
            parsed_hdr.is_ok(),
        ));

        bus.bus_cpu_write(0xC000, 1);
        bus.bus_cpu_write(0xC001, 0);
        bus.bus_cpu_write(0xE001, 1);
        bus.cartridge.on_a12_rising_edge(100);
        bus.cartridge.on_a12_rising_edge(200);
        let mmc3_irq = bus.cartridge.irq_pending();
        let step_rep = bus.bus_step_cpu_cycles(1_000);
        checks.push(check(
            "NesConsoleBus MMC3 A12 IRQ and cycle step succeed",
            mmc3_irq && step_rep.is_ok(),
        ));

        let _ = bus.cartridge.chr_read(0x0000);
        let bus_render = bus.bus_render_audio_i16(14_890, &mut pcm_out);
        checks.push(check(
            "NesConsoleBus audio rendering succeeds",
            bus_render.is_ok(),
        ));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/sim-nes-apu-mappers",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
