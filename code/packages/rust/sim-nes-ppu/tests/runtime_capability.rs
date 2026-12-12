//! # `VER08b` Runtime Capability Conformance for `sim-nes-ppu`
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure
//! computation). This test exercises the full zero-allocation public API
//! inside a sandboxed process (seccomp-bpf + Landlock + strace on Linux when
//! `RCG_STRICT=1`), keeping all Phase A/B buffers `< 1 MiB` (`256x240x4 = 240 KiB`)
//! and avoiding large `Mos6502Simulator::step()` snapshot allocations in Phase B.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use mos6502_simulator::Mos6502Simulator;
use palette_indexed::PixelContainer;
use sim_nes_ppu::bridge_6502::{
    bridge_oam_dma_from_cpu, bridge_ppu_read, bridge_ppu_write, bridge_trigger_nmi,
};
use sim_nes_ppu::{
    apply_color_emphasis, build_master_palette, mask_palette_address, mask_palette_index,
    master_palette_entry, step_one_dot, validate_ppu_state, validate_step_budget, ChrBus,
    FlatChrRam, MirroringMode, Ppu2C02, SCREEN_HEIGHT, SCREEN_WIDTH,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    // Pre-allocate < 1 MiB Phase A buffers so the sandboxed exercise phase
    // never triggers large-buffer mmap/mremap syscalls.
    let mut ppu = Ppu2C02::new_ppu(MirroringMode::Horizontal);
    let mut chr = FlatChrRam::new_chr_ram();
    let mut dst = PixelContainer::new(SCREEN_WIDTH as u32, SCREEN_HEIGHT as u32);
    let mut sim = Mos6502Simulator::new(65_536);

    Box::new(move || {
        let mut checks = Vec::with_capacity(8);

        chr.chr_write(0x1010, 0xFF);
        ppu.ppu_write_ciram(0x2000, 1);
        ppu.ppu_write_palette(0x3F10, 0x21);
        checks.push(check(
            "palette backdrop aliasing maps $3F10 -> $3F00",
            mask_palette_address(0x3F10) == 0
                && mask_palette_index(16) == Ok(0)
                && ppu.ppu_read_palette(0x3F00) == 0x21,
        ));

        let master = build_master_palette();
        let entry = master_palette_entry(0x21);
        let tinted = apply_color_emphasis(entry, 0x01);
        checks.push(check(
            "master palette and emphasis lookup valid",
            master.entry(0x21) == Ok(entry) && tinted[3] == 255,
        ));

        let write_res = bridge_ppu_write(&mut ppu, &mut chr, 0x2001, 0x1E);
        let read_res = bridge_ppu_read(&mut ppu, &mut chr, 0x2002);
        checks.push(check(
            "MMIO bridge read/write succeeds",
            write_res.is_ok() && read_res.is_ok(),
        ));

        let snap = ppu.ppu_timing_snapshot();
        checks.push(check(
            "warrant state helpers succeed",
            validate_step_budget(341) == Ok(true)
                && validate_ppu_state(snap) == Ok(true)
                && step_one_dot(snap).is_ok(),
        ));

        ppu.ppu_write_oam(0, 10);
        ppu.ppu_write_oam(1, 1);
        ppu.ppu_write_oam(2, 0);
        ppu.ppu_write_oam(3, 10);
        let step_res = ppu.ppu_step_frame(&mut chr);
        checks.push(check(
            "full NTSC frame step succeeds",
            step_res.map(|r| r.frames_completed) == Ok(1),
        ));

        let blit_res = ppu.ppu_blit_to_container(&mut dst);
        checks.push(check(
            "blit into 256x240 PixelContainer succeeds",
            blit_res.is_ok(),
        ));

        sim.mem.write_byte(0xFFFA, 0x00);
        sim.mem.write_byte(0xFFFB, 0x03);
        let dma_res = bridge_oam_dma_from_cpu(&mut ppu, &sim, 0x02, false);
        let nmi_res = bridge_trigger_nmi(&mut sim);
        checks.push(check(
            "zero-alloc 6502 bridge DMA and NMI vector dispatch succeed",
            dma_res == Ok(513) && nmi_res == Ok(0x0300),
        ));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/sim-nes-ppu",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
