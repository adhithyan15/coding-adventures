//! # `VER08b` runtime capability conformance for `sim-gameboy-ppu` (`RCG001`)
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Phase A (`prepare`) pre-allocates `GameBoyPpu`, `Z80Simulator`, and
//! `PixelContainer(160, 144)` (< 1 MiB) before arming the seccomp-bpf sandbox.
//! Phase B executes strictly zero-allocation PPU, Warrant, palette blit, and
//! `bridge_cpu` primitives inside a pre-sized `Vec::with_capacity(16)`.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use sim_gameboy_ppu::{
    advance_scanline_ly, bridge_dispatch_interrupt, bridge_oam_dma_from_cpu, bridge_ppu_read,
    bridge_ppu_write, bridge_sync_ppu_to_cpu, compute_mode3_dots, validate_ppu_timing,
    validate_step_budget, window_triggers_on_line, DmgPalettePreset, GameBoyInterrupt, GameBoyPpu,
    PixelContainer, Z80Simulator, CYCLES_PER_FRAME, LCD_HEIGHT, LCD_WIDTH, OAM_SIZE, REG_IE,
    REG_IF, VECTOR_VBLANK,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    let mut ppu = GameBoyPpu::new_ppu();
    let mut cpu = Z80Simulator::new(65536);
    cpu.regs.sp = 0xFFFE;
    cpu.mem.write_byte(usize::from(REG_IE), 0x03);
    for i in 0..OAM_SIZE {
        cpu.mem.write_byte(0xC000 + i, (i as u8).wrapping_add(1));
    }
    let mut container = PixelContainer::new(u32::from(LCD_WIDTH), u32::from(LCD_HEIGHT));
    let dma_payload = [0x10u8; OAM_SIZE];

    Box::new(move || {
        let mut checks = Vec::with_capacity(16);

        // 1. Top-level Warrant entry points
        checks.push(check(
            "validate_step_budget",
            validate_step_budget(u64::from(CYCLES_PER_FRAME)) == Ok(true),
        ));
        checks.push(check(
            "validate_ppu_timing",
            validate_ppu_timing(0, 0, 2) == Ok(true) && validate_ppu_timing(144, 0, 1) == Ok(true),
        ));
        checks.push(check(
            "compute_mode3_dots",
            compute_mode3_dots(3, 2, true) == Ok(193),
        ));
        checks.push(check(
            "advance_scanline_ly",
            advance_scanline_ly(153) == Ok(0),
        ));
        checks.push(check(
            "window_triggers_on_line",
            window_triggers_on_line(true, true, 10, 10, 7) == Ok(true),
        ));

        // 2. Zero-alloc PPU MMIO, DMA, stepping, and palette blit
        let mmio_ok = ppu.ppu_mmio_write(0xFF47, 0xE4).is_ok()
            && ppu.ppu_mmio_read(0xFF47) == Ok(0xE4)
            && ppu.ppu_oam_dma(0xC1, &dma_payload).is_ok();
        checks.push(check("ppu_mmio_and_dma", mmio_ok));

        let step_ok = ppu
            .ppu_step_frame()
            .is_ok_and(|out| out.vblank_triggered && out.frames_completed == 1);
        checks.push(check("ppu_step_frame", step_ok));

        let blit_ok = ppu
            .ppu_blit_to_container(DmgPalettePreset::DmgGreen, &mut container)
            .is_ok_and(|written| written == usize::from(LCD_WIDTH) * usize::from(LCD_HEIGHT));
        checks.push(check("ppu_blit_to_container", blit_ok));

        // 3. Zero-alloc Z80 bridge primitives (no Z80Simulator::step inside Phase B)
        let bridge_ok = bridge_ppu_write(&mut ppu, &mut cpu, 0xFF42, 0x12).is_ok()
            && bridge_ppu_read(&ppu, &cpu, 0xFF42) == 0x12
            && bridge_oam_dma_from_cpu(&mut ppu, &mut cpu, 0xC0).is_ok()
            && ppu.ppu_read_oam_direct(0) == Ok(1);
        checks.push(check("bridge_mmio_and_dma", bridge_ok));

        cpu.iff1 = true;
        cpu.pc = 0x0150;
        cpu.mem.write_byte(usize::from(REG_IF), 0x01);
        bridge_sync_ppu_to_cpu(&mut ppu, &mut cpu);
        let irq = bridge_dispatch_interrupt(&mut cpu);
        checks.push(check(
            "bridge_dispatch_vblank",
            irq == Some(GameBoyInterrupt::VBlank) && cpu.pc == VECTOR_VBLANK,
        ));

        ppu.ppu_hard_reset();
        checks.push(check(
            "ppu_hard_reset",
            ppu.total_cycles_executed() == 0 && ppu.current_ly() == 0,
        ));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/sim-gameboy-ppu",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
