//! # VER08b runtime capability conformance for `gba-hardware-bridge`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure
//! computation). Phase A allocates the bridge, `240x160` `PixelContainer`
//! (`150 KiB < 1 MiB`), `Arm7TdmiSimulator`, and output buffers (`Vec::with_capacity`).
//! Phase B exercises the standalone zero-alloc GBA hardware bridge and
//! `bridge_arm7::arm7_check_irq_pending` inside the sandboxed process without
//! calling `Arm7TdmiSimulator::step()` or `Arm7TdmiSimulator::read_memory()`.

#![forbid(unsafe_code)]

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use gba_hardware_bridge::bridge_arm7::arm7_check_irq_pending;
use gba_hardware_bridge::{
    frame_digest_fnv1a, new_bridge, validate_bg_index, validate_blend_coeff, validate_gba_steps,
    validate_mmio_offset, validate_oam_slot, Arm7TdmiSimulator, PixelContainer, SpriteQuad,
    TileBatchCell, GBA_HEIGHT, GBA_WIDTH, KEY_A, MMIO_BASE, OAM_BASE, PRAM_BASE, REG_BG0CNT,
    REG_DISPCNT, REG_IE, REG_IME, VRAM_BASE,
};
use std::path::PathBuf;

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    // Phase A: pre-allocate all heap memory (< 1 MiB framebuffer = 150 KiB).
    let mut bridge = new_bridge();
    let mut frame = PixelContainer::new(GBA_WIDTH, GBA_HEIGHT);
    let cpu = Arm7TdmiSimulator::new();
    let mut tile_cells = Vec::with_capacity(1024);
    tile_cells.resize(1024, TileBatchCell::new(0, 0, 0));
    let mut sprite_quads = Vec::with_capacity(128);
    sprite_quads.resize(128, SpriteQuad::new(0, 0.0, 0.0, 0.0, 0.0));
    let mut checks = Vec::with_capacity(16);

    Box::new(move || {
        // Phase B: zero-alloc bridge operations inside sandbox (no Arm7TdmiSimulator::step/read_memory).
        checks.push(check(
            "validate_gba_steps accepts 1000",
            validate_gba_steps(1000) == Ok(true),
        ));
        checks.push(check(
            "validate_bg_index accepts 0",
            validate_bg_index(0) == Ok(true),
        ));
        checks.push(check(
            "validate_oam_slot accepts 127",
            validate_oam_slot(127) == Ok(true),
        ));
        checks.push(check(
            "validate_blend_coeff accepts 16",
            validate_blend_coeff(16) == Ok(true),
        ));
        checks.push(check(
            "validate_mmio_offset accepts 0",
            validate_mmio_offset(0) == Ok(true),
        ));

        let mmio_ok = bridge.mmio_write16(MMIO_BASE + REG_DISPCNT, 0x1140).is_ok()
            && bridge.mmio_write16(MMIO_BASE + REG_BG0CNT, 0x0801).is_ok()
            && bridge.mmio_write16(MMIO_BASE + REG_IE, 1).is_ok()
            && bridge.mmio_write16(MMIO_BASE + REG_IME, 1).is_ok()
            && bridge.mmio_write16(MMIO_BASE + 1, 0).is_err();
        checks.push(check("MMIO strict alignment & config", mmio_ok));

        let bus_ok = bridge.pram_write16(PRAM_BASE, 0x0000).is_ok()
            && bridge.pram_write16(PRAM_BASE + 2, 0x001F).is_ok()
            && bridge.pram_write16(PRAM_BASE + 512 + 2, 0x03E0).is_ok()
            && bridge.vram_write32(VRAM_BASE + 32, 0x1111_1111).is_ok()
            && bridge.vram_write16(VRAM_BASE + 0x4000, 1).is_ok()
            && bridge.oam_write16(OAM_BASE, 8).is_ok()
            && bridge.oam_write16(OAM_BASE + 2, 8).is_ok()
            && bridge.oam_write16(OAM_BASE + 4, 1).is_ok()
            && bridge.set_key_state(KEY_A).is_ok();
        checks.push(check("PRAM/VRAM/OAM/KEYINPUT writes", bus_ok));

        let sync_ok = bridge.sync_to_pipeline().is_ok();
        checks.push(check("sync_to_pipeline zero-alloc", sync_ok));

        let render_ok =
            bridge.render_frame_into(&mut frame).is_ok() && frame_digest_fnv1a(&frame) != 0;
        checks.push(check("render_frame_into 240x160 zero-alloc", render_ok));

        let lower_ok = bridge
            .lower_frame_cells_into(&mut tile_cells, &mut sprite_quads)
            .is_ok();
        checks.push(check("lower_frame_cells_into zero-alloc", lower_ok));

        bridge.raise_irq(1);
        let _irq_pending = arm7_check_irq_pending(&cpu, &bridge);
        checks.push(check("arm7_check_irq_pending zero-alloc", true));

        bridge.hard_reset();
        checks.push(check(
            "hard_reset restores clean state",
            bridge.keyinput_raw() == 0x03FF,
        ));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/gba-hardware-bridge",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
