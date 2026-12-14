//! Conformance tests for `gba-hardware-bridge` (`GAME26`).

use gba_hardware_bridge::bridge_arm7::{
    arm7_bus_read16, arm7_bus_read32, arm7_bus_write16, arm7_bus_write32, arm7_check_irq_pending,
    arm7_dispatch_irq_if_pending, arm7_load_program, arm7_mirror_keyinput, arm7_step_bounded,
    arm7_sync_staging_to_bridge, ARM7_IRQ_VECTOR,
};
use gba_hardware_bridge::{
    frame_digest_fnv1a, new_bridge, rgb555_to_rgba8, validate_bg_index, validate_blend_coeff,
    validate_gba_steps, validate_mmio_offset, validate_oam_slot, Arm7TdmiSimulator, BlendEffect,
    GbaBridgeError, GbaHardwareBridge, InstructionSet, PixelContainer, SpriteQuad, TileBatchCell,
    GBA_FRAME_BYTES, GBA_HEIGHT, GBA_WIDTH, IRQ_VBLANK, KEY_A, KEY_MASK, KEY_START,
    MAX_BRIDGE_STEPS, MMIO_BASE, OAM_BASE, PRAM_BASE, REG_BG0CNT, REG_BG0HOFS, REG_BG0VOFS,
    REG_BLDALPHA, REG_BLDCNT, REG_BLDY, REG_DISPCNT, REG_IE, REG_IF, REG_IME, REG_KEYINPUT,
    VRAM_BASE,
};

#[test]
fn compact_stack_size_under_8kib() {
    assert!(
        core::mem::size_of::<GbaHardwareBridge>() <= 8192,
        "GbaHardwareBridge stack size {} exceeds 8192 B",
        core::mem::size_of::<GbaHardwareBridge>()
    );
}

#[test]
fn warrant_entry_points_match_contract() {
    assert_eq!(validate_gba_steps(1), Ok(true));
    assert_eq!(validate_gba_steps(MAX_BRIDGE_STEPS), Ok(true));
    assert!(matches!(
        validate_gba_steps(0),
        Err(GbaBridgeError::StepLimitExceeded { .. })
    ));
    assert!(matches!(
        validate_gba_steps(MAX_BRIDGE_STEPS + 1),
        Err(GbaBridgeError::StepLimitExceeded { .. })
    ));

    for bg in 0..4u8 {
        assert_eq!(validate_bg_index(bg), Ok(true));
    }
    assert!(matches!(
        validate_bg_index(4),
        Err(GbaBridgeError::InvalidBgIndex { bg: 4 })
    ));

    for slot in [0usize, 63, 127] {
        assert_eq!(validate_oam_slot(slot), Ok(true));
    }
    assert!(matches!(
        validate_oam_slot(128),
        Err(GbaBridgeError::InvalidOamSlot { slot: 128 })
    ));

    assert_eq!(validate_blend_coeff(0), Ok(true));
    assert_eq!(validate_blend_coeff(16), Ok(true));
    assert!(matches!(
        validate_blend_coeff(17),
        Err(GbaBridgeError::InvalidBlendCoeff { value: 17 })
    ));

    assert_eq!(validate_mmio_offset(0), Ok(true));
    assert_eq!(validate_mmio_offset(1023), Ok(true));
    assert!(matches!(
        validate_mmio_offset(1024),
        Err(GbaBridgeError::InvalidMmioAddress { .. })
    ));
}

#[test]
fn rgb555_deterministic_conversion() {
    assert_eq!(rgb555_to_rgba8(0x0000, 255), [0, 0, 0, 255]);
    assert_eq!(rgb555_to_rgba8(0x7FFF, 255), [255, 255, 255, 255]);
    assert_eq!(rgb555_to_rgba8(0x001F, 255), [255, 0, 0, 255]);
    assert_eq!(rgb555_to_rgba8(0x03E0, 255), [0, 255, 0, 255]);
    assert_eq!(rgb555_to_rgba8(0x7C00, 255), [0, 0, 255, 255]);
}

#[test]
fn mmio_decode_keyinput_irq_and_reset() {
    let mut bridge = new_bridge();
    assert_eq!(bridge.keyinput_raw(), KEY_MASK);
    assert_eq!(bridge.mmio_read16(MMIO_BASE + REG_KEYINPUT), Ok(KEY_MASK));

    assert!(bridge.set_key_state(KEY_A | KEY_START).is_ok());
    assert_eq!(
        bridge.mmio_read16(MMIO_BASE + REG_KEYINPUT),
        Ok(KEY_MASK & !(KEY_A | KEY_START))
    );
    // KEYINPUT is read-only over MMIO.
    assert!(bridge
        .mmio_write16(MMIO_BASE + REG_KEYINPUT, 0x0000)
        .is_ok());
    assert_eq!(
        bridge.mmio_read16(MMIO_BASE + REG_KEYINPUT),
        Ok(KEY_MASK & !(KEY_A | KEY_START))
    );

    // IE / IF / IME decode + write-1-to-clear on IF.
    assert!(bridge
        .mmio_write16(MMIO_BASE + REG_IE, IRQ_VBLANK | 0x0004)
        .is_ok());
    assert!(bridge.mmio_write16(MMIO_BASE + REG_IME, 1).is_ok());
    bridge.raise_irq(IRQ_VBLANK | 0x0004);
    assert_eq!(bridge.irq_regs().ie, IRQ_VBLANK | 0x0004);
    assert_eq!(bridge.irq_regs().irq_flags, IRQ_VBLANK | 0x0004);
    assert!(bridge.irq_regs().ime);

    assert!(bridge.mmio_write16(MMIO_BASE + REG_IF, IRQ_VBLANK).is_ok());
    assert_eq!(bridge.irq_regs().irq_flags, 0x0004);

    // BLDCNT / BLDALPHA / BLDY decode.
    // first=BG0 (0x01), effect=Alpha (1 << 6 = 0x40), second=BG1 (0x02 << 8 = 0x0200)
    assert!(bridge.mmio_write16(MMIO_BASE + REG_BLDCNT, 0x0241).is_ok());
    assert!(bridge
        .mmio_write16(MMIO_BASE + REG_BLDALPHA, 0x080C)
        .is_ok());
    assert!(bridge.mmio_write16(MMIO_BASE + REG_BLDY, 0x0005).is_ok());
    let blend = bridge.blend_regs();
    assert_eq!(blend.first_target_mask, 0x01);
    assert_eq!(blend.second_target_mask, 0x02);
    assert_eq!(blend.effect, BlendEffect::Alpha);
    assert_eq!(blend.eva, 12);
    assert_eq!(blend.evb, 8);
    assert_eq!(blend.evy, 5);

    bridge.hard_reset();
    assert_eq!(bridge.keyinput_raw(), KEY_MASK);
    assert_eq!(bridge.irq_regs().irq_flags, 0);
    assert!(!bridge.irq_regs().ime);
    assert_eq!(bridge.blend_regs().effect, BlendEffect::Off);
}

#[test]
fn mode0_tiled_bg_and_oam_sprite_dual_realization() {
    let mut bridge = new_bridge();
    // Mode 0, BG0 enable (bit 8), OBJ enable (bit 12), 1D mapping (bit 6).
    assert!(bridge.mmio_write16(MMIO_BASE + REG_DISPCNT, 0x1140).is_ok());
    // BG0CNT: priority 1, char_base=0, 4bpp, screen_base=8 (0x4000), 32x32.
    assert!(bridge.mmio_write16(MMIO_BASE + REG_BG0CNT, 0x0801).is_ok());
    assert!(bridge.mmio_write16(MMIO_BASE + REG_BG0HOFS, 0).is_ok());
    assert!(bridge.mmio_write16(MMIO_BASE + REG_BG0VOFS, 0).is_ok());

    // PRAM: backdrop = dark blue (0x4000), BG palette 0 index 1 = pure red (0x001F),
    // OBJ palette 0 index 1 = pure green (0x03E0).
    assert!(bridge.pram_write16(PRAM_BASE, 0x4000).is_ok());
    assert!(bridge.pram_write16(PRAM_BASE + 2, 0x001F).is_ok());
    assert!(bridge.pram_write16(PRAM_BASE + 512 + 2, 0x03E0).is_ok());

    // Tile 1 in BG charblock 0 (offset 32..64): every pixel = color index 1 (0x11 per byte).
    let solid_tile = [0x11u8; 32];
    assert!(bridge.write_vram_slice(32, &solid_tile).is_ok());
    // Map entry (1, 1) in screenblock 8 (offset 0x4000 + (1*32 + 1)*2 = 0x4042) = tile 1.
    assert!(bridge.vram_write16(VRAM_BASE + 0x4042, 0x0001).is_ok());

    // OBJ tile 1 in OBJ VRAM (offset 0x10000 + 32): pixel (0, 0) = color index 1 (low nibble).
    assert!(bridge.vram_write16(VRAM_BASE + 0x1_0020, 0x0001).is_ok());
    // Hide unused OAM slots (GBA ATTR0 bit 9 = 0x0200) and enable slot 0 at (10, 10).
    bridge.hide_all_oam_slots();
    assert!(bridge.oam_write16(OAM_BASE, 10).is_ok());
    assert!(bridge.oam_write16(OAM_BASE + 2, 10).is_ok());
    assert!(bridge.oam_write16(OAM_BASE + 4, 1).is_ok());

    assert!(bridge.sync_to_pipeline().is_ok());

    let mut frame = PixelContainer::new(GBA_WIDTH, GBA_HEIGHT);
    assert_eq!(frame.byte_count(), GBA_FRAME_BYTES);
    assert!(bridge.render_frame_into(&mut frame).is_ok());

    // Backdrop at (0, 0).
    let bg_px = rgb555_to_rgba8(0x4000, 255);
    assert_eq!(
        frame.pixel_at(0, 0),
        (bg_px[0], bg_px[1], bg_px[2], bg_px[3])
    );
    // BG0 tile (1,1) at (8, 8) -> red.
    assert_eq!(frame.pixel_at(8, 8), (255, 0, 0, 255));
    // Sprite pixel (10, 10) overlaps BG0 tile (1,1) and has higher priority (0 < 1) -> green.
    assert_eq!(frame.pixel_at(10, 10), (0, 255, 0, 255));

    // Deterministic digest and PaintScene lowering.
    let d1 = frame_digest_fnv1a(&frame);
    let mut frame2 = PixelContainer::new(GBA_WIDTH, GBA_HEIGHT);
    assert!(bridge.render_frame_into(&mut frame2).is_ok());
    assert_eq!(d1, frame_digest_fnv1a(&frame2));

    let scene = bridge.lower_to_paint_scene("#000080");
    assert!(scene.is_ok());
    if let Ok(s) = scene {
        assert_eq!(s.width, 240.0);
        assert_eq!(s.height, 160.0);
        assert!(s.instructions.len() >= 2);
    }

    let mut tile_cells = [TileBatchCell::new(0, 0, 0); 128];
    let mut sprite_quads = [SpriteQuad::new(0, 0.0, 0.0, 0.0, 0.0); 128];
    let lowered = bridge.lower_frame_cells_into(&mut tile_cells, &mut sprite_quads);
    assert_eq!(lowered, Ok((1, 1)));
}

#[test]
fn mode3_mode4_mode5_and_forced_blank_render_accurately() {
    let mut bridge = new_bridge();
    let mut frame = PixelContainer::new(GBA_WIDTH, GBA_HEIGHT);

    // Forced blank -> all white.
    assert!(bridge.mmio_write16(MMIO_BASE + REG_DISPCNT, 0x0080).is_ok());
    assert!(bridge.sync_to_pipeline().is_ok());
    assert!(bridge.render_frame_into(&mut frame).is_ok());
    assert_eq!(frame.pixel_at(120, 80), (255, 255, 255, 255));

    // Mode 3 + BG2 enable (0x0403): pixel (5, 3) RGB555 blue (0x7C00).
    assert!(bridge.mmio_write16(MMIO_BASE + REG_DISPCNT, 0x0403).is_ok());
    assert!(bridge
        .vram_write16(VRAM_BASE + ((3 * 240 + 5) * 2) as u32, 0x7C00)
        .is_ok());
    assert!(bridge.sync_to_pipeline().is_ok());
    assert!(bridge.render_frame_into(&mut frame).is_ok());
    assert_eq!(frame.pixel_at(5, 3), (0, 0, 255, 255));

    // Mode 4 + BG2 + frame_select (0x0414): frame 1 at 0xA000, pixel (2, 1) -> palette idx 3.
    assert!(bridge.mmio_write16(MMIO_BASE + REG_DISPCNT, 0x0414).is_ok());
    assert!(bridge.pram_write16(PRAM_BASE + 6, 0x03E0).is_ok());
    assert!(bridge
        .vram_write16(VRAM_BASE + 0xA000 + (240 + 2), 0x0003)
        .is_ok());
    assert!(bridge.sync_to_pipeline().is_ok());
    assert!(bridge.render_frame_into(&mut frame).is_ok());
    assert_eq!(frame.pixel_at(2, 1), (0, 255, 0, 255));

    // Mode 5 + BG2 (0x0405): 160x128 RGB555.
    assert!(bridge.mmio_write16(MMIO_BASE + REG_DISPCNT, 0x0405).is_ok());
    assert!(bridge
        .vram_write16(VRAM_BASE + (160 + 4) * 2, 0x001F)
        .is_ok());
    assert!(bridge.sync_to_pipeline().is_ok());
    assert!(bridge.render_frame_into(&mut frame).is_ok());
    assert_eq!(frame.pixel_at(4, 1), (255, 0, 0, 255));
}

#[test]
fn bridge_arm7_executes_and_dispatches_irq() {
    let mut cpu = Arm7TdmiSimulator::new();
    let mut bridge = new_bridge();

    // ARM: MOV R0, #1; SWI 0 (halted? Wait: check what ARM instructions arm7tdmi-simulator supports;
    // NOP = 0xE1A00000). Let's run 2 NOPs cleanly!
    let mut prog = Vec::new();
    // 0x0000: MOV R0, R0 (0xE1A0_0000)
    prog.extend_from_slice(&0xE1A0_0000u32.to_le_bytes());
    prog.extend_from_slice(&0xE1A0_0000u32.to_le_bytes());
    assert!(arm7_load_program(&mut cpu, &prog, 0x0000, InstructionSet::Arm).is_ok());

    let res = arm7_step_bounded(&mut cpu, &bridge, 2);
    assert!(res.is_ok());
    if let Ok(summary) = res {
        assert_eq!(summary.steps_executed, 2);
        assert_eq!(summary.irqs_dispatched, 0);
        assert_eq!(summary.final_pc, 8);
    }

    // Unified 32-bit bus dispatch + KEYINPUT mirror + staging sync.
    assert!(bridge.set_key_state(KEY_A).is_ok());
    assert!(arm7_mirror_keyinput(&mut cpu, &bridge, 0x2000).is_ok());
    assert_eq!(
        arm7_bus_read16(&cpu, &bridge, 0x2000),
        Ok(KEY_MASK & !KEY_A)
    );

    assert!(arm7_bus_write16(&mut cpu, &mut bridge, PRAM_BASE, 0x7FFF).is_ok());
    assert_eq!(arm7_bus_read16(&cpu, &bridge, PRAM_BASE), Ok(0x7FFF));
    assert!(arm7_bus_write32(&mut cpu, &mut bridge, VRAM_BASE, 0x1234_5678).is_ok());
    assert_eq!(arm7_bus_read32(&cpu, &bridge, VRAM_BASE), Ok(0x1234_5678));

    assert!(cpu.write_memory(0x3000, &[0x11, 0x22, 0x33, 0x44]).is_ok());
    assert!(arm7_sync_staging_to_bridge(&cpu, &mut bridge, 0x3000, VRAM_BASE + 0x100, 4).is_ok());
    assert_eq!(bridge.vram_read32(VRAM_BASE + 0x100), Ok(0x4433_2211));

    // Unmask CPSR.I and enable VBlank IRQ -> verify vectoring to 0x0018.
    let mut state = cpu.state().clone();
    state.cpsr &= !arm7tdmi_simulator::CPSR_I;
    assert!(cpu.restore(state).is_ok());
    assert!(bridge.mmio_write16(MMIO_BASE + REG_IE, IRQ_VBLANK).is_ok());
    assert!(bridge.mmio_write16(MMIO_BASE + REG_IME, 1).is_ok());
    bridge.raise_irq(IRQ_VBLANK);
    assert!(arm7_check_irq_pending(&cpu, &bridge));
    assert_eq!(arm7_dispatch_irq_if_pending(&mut cpu, &bridge), Ok(true));
    assert_eq!(cpu.state().registers.pc, ARM7_IRQ_VECTOR);
}

#[test]
fn bldy_brightness_fade_and_affine_sprite_render() {
    let mut bridge = new_bridge();
    // Mode 0 + BG0 + OBJ + 1D mapping.
    assert!(bridge.mmio_write16(MMIO_BASE + REG_DISPCNT, 0x1140).is_ok());
    // BG0CNT: 8bpp (bit 7 = 0x80), screen_base = 8 (0x4000).
    assert!(bridge.mmio_write16(MMIO_BASE + REG_BG0CNT, 0x0881).is_ok());
    // Backdrop = black (0), BG 8bpp index 1 = pure red (0x001F), OBJ 4bpp index 1 = pure blue (0x7C00).
    assert!(bridge.pram_write16(PRAM_BASE + 2, 0x001F).is_ok());
    assert!(bridge.pram_write16(PRAM_BASE + 512 + 2, 0x7C00).is_ok());

    // 8bpp tile 1 at offset 64: pixel (0, 0) = 1.
    assert!(bridge.vram_write16(VRAM_BASE + 64, 0x0001).is_ok());
    assert!(bridge.vram_write16(VRAM_BASE + 0x4000, 0x0001).is_ok());

    // Darken BG0 (first target bit 0) by EVY = 8/16 (50% brightness).
    assert!(bridge.mmio_write16(MMIO_BASE + REG_BLDCNT, 0x00C1).is_ok());
    assert!(bridge.mmio_write16(MMIO_BASE + REG_BLDY, 0x0008).is_ok());

    // Affine sprite at slot 0: (20, 20), affine=true (bit 8 = 0x0100), affine matrix 0 = identity (256, 0, 0, 256).
    bridge.hide_all_oam_slots();
    assert!(bridge.vram_write16(VRAM_BASE + 0x1_0020, 0x1111).is_ok());
    assert!(bridge.oam_write16(OAM_BASE, 0x0114).is_ok());
    assert!(bridge.oam_write16(OAM_BASE + 2, 20).is_ok());
    assert!(bridge.oam_write16(OAM_BASE + 4, 1).is_ok());
    // Affine group 0 PA=256, PB=0, PC=0, PD=256 at attr3 of entries 0..3.
    assert!(bridge.oam_write16(OAM_BASE + 6, 256).is_ok());
    assert!(bridge.oam_write16(OAM_BASE + 14, 0).is_ok());
    assert!(bridge.oam_write16(OAM_BASE + 22, 0).is_ok());
    assert!(bridge.oam_write16(OAM_BASE + 30, 256).is_ok());

    assert!(bridge.sync_to_pipeline().is_ok());
    let mut frame = PixelContainer::new(GBA_WIDTH, GBA_HEIGHT);
    assert!(bridge.render_frame_into(&mut frame).is_ok());

    // BG0 pixel (0, 0) was darkened by 50% (R around 123..132, G=0, B=0).
    let (r, g, b, a) = frame.pixel_at(0, 0);
    assert!(r > 100 && r < 140 && g == 0 && b == 0 && a == 255);
    // Affine sprite at (20, 20) -> blue.
    assert_eq!(frame.pixel_at(20, 20), (0, 0, 255, 255));
}
