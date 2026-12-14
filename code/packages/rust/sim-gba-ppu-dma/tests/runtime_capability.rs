//! Runtime capability conformance gate (`VER08b`) for `sim-gba-ppu-dma`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Phase A pre-allocates `GbaHardware` (96 KiB VRAM + 1 KiB PRAM + 1 KiB OAM +
//! 75 KiB RGB555 framebuffer), `Arm7TdmiSimulator` (64 KiB RAM), and
//! `PixelContainer(240, 160)` (`150 KiB < 1 MiB`) prior to arming `Rings::ALL`
//! seccomp + Landlock sandboxing so Phase B executes strictly zero-alloc
//! primitives (NEVER calling `Arm7TdmiSimulator::step()` or `read_memory()`).

#![forbid(unsafe_code)]

use std::path::PathBuf;

use arm7tdmi_simulator::Arm7TdmiSimulator;
use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use sim_gba_ppu_dma::registers::{REG_DISPCNT, REG_DISPSTAT};
use sim_gba_ppu_dma::{
    validate_dma_word_count, validate_framebuffer_bytes, validate_mmio_alignment,
    validate_scanline_dot, validate_step_cycles, validate_video_mode, GbaError, GbaHardware,
    PixelContainer, CYCLES_PER_SCANLINE, FRAME_RGBA_BYTES, IRQ_VBLANK, LCD_HEIGHT, LCD_WIDTH,
    PRAM_BASE, REG_IE, REG_IME, VRAM_BASE,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    // Pre-allocate all buffers (< 1 MiB total) in Phase A before sandboxing.
    let mut hw = GbaHardware::new();
    let mut cpu = Arm7TdmiSimulator::new();
    let mut container = PixelContainer::new(LCD_WIDTH as u32, LCD_HEIGHT as u32);

    Box::new(move || {
        let mut checks = Vec::with_capacity(8);

        let warrant_ok = validate_step_cycles(280_896).is_ok()
            && validate_step_cycles(0) == Err(GbaError::InvalidStepCycles { cycles: 0 })
            && validate_mmio_alignment(0x0400_0000, 4).is_ok()
            && validate_mmio_alignment(0x0400_0002, 4).is_err()
            && validate_video_mode(5).is_ok()
            && validate_video_mode(6).is_err()
            && validate_scanline_dot(227, 1231).is_ok()
            && validate_dma_word_count(3, 0) == Ok(65_536)
            && validate_framebuffer_bytes(FRAME_RGBA_BYTES).is_ok();
        checks.push(check("warrant contract validators", warrant_ok));

        hw.gba_hard_reset();
        let setup_ok = hw
            .bridge_write_u16(&mut cpu, REG_DISPCNT, 3 | (1 << 10))
            .is_ok()
            && hw.bridge_write_u16(&mut cpu, REG_DISPSTAT, 1 << 3).is_ok()
            && hw.bridge_write_u16(&mut cpu, REG_IE, IRQ_VBLANK).is_ok()
            && hw.bridge_write_u16(&mut cpu, REG_IME, 1).is_ok()
            && hw.bridge_write_u16(&mut cpu, VRAM_BASE, 0x001F).is_ok()
            && hw.bridge_write_u16(&mut cpu, PRAM_BASE, 0x7FFF).is_ok();
        checks.push(check("zero-alloc MMIO and memory writes", setup_ok));

        let step_ok = hw
            .bridge_step_devices(&mut cpu, CYCLES_PER_SCANLINE)
            .is_ok();
        checks.push(check("zero-alloc PPU scanline step", step_ok));

        let blit_ok = hw.ppu.blit_to_pixel_container(&mut container).is_ok()
            && container.pixel_at(0, 0) == (255, 0, 0, 255);
        checks.push(check("zero-alloc PixelContainer blit", blit_ok));

        // Immediate DMA transfer from CPU RAM (0x0100) to PRAM (0x0500_0000).
        let dma_ok = hw.bridge_write_u32(&mut cpu, 0x0100, 0x03E0_001F).is_ok()
            && hw.bridge_write_u32(&mut cpu, 0x0400_00B0, 0x0100).is_ok()
            && hw
                .bridge_write_u32(&mut cpu, 0x0400_00B4, PRAM_BASE)
                .is_ok()
            && hw.bridge_write_u16(&mut cpu, 0x0400_00B8, 1).is_ok()
            && hw
                .bridge_write_u16(&mut cpu, 0x0400_00BA, (1 << 15) | (1 << 10))
                .is_ok()
            && hw.bridge_read_u32(&cpu, PRAM_BASE) == Ok(0x03E0_001F);
        checks.push(check("zero-alloc DMA0 immediate transfer", dma_ok));

        let align_ok = hw.bridge_read_u16(&cpu, 0x0400_0001)
            == Err(GbaError::UnalignedAccess {
                address: 0x0400_0001,
                width: 2,
            })
            && hw.bridge_read_u32(&cpu, 0x0400_0002)
                == Err(GbaError::UnalignedAccess {
                    address: 0x0400_0002,
                    width: 4,
                });
        checks.push(check("CWE-843 unaligned rejection", align_ok));

        let _pending = hw.bridge_irq_pending(&cpu);
        hw.bridge_ack_irq(IRQ_VBLANK);
        checks.push(check("zero-alloc IRQ pending check", true));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/sim-gba-ppu-dma",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
