//! Conformance and hardware-accuracy test suite for `sim-gameboy-ppu` (`GAME28a`).

#![forbid(unsafe_code)]

use std::mem::size_of;

use sim_gameboy_ppu::{
    advance_scanline_ly, bridge_dispatch_interrupt, bridge_oam_dma_from_cpu, bridge_ppu_read,
    bridge_ppu_write, bridge_step_instruction, bridge_sync_ppu_to_cpu, compute_mode3_dots,
    validate_ppu_timing, validate_step_budget, window_triggers_on_line, DmgPalettePreset,
    GameBoyInterrupt, GameBoyPpu, PixelContainer, PpuMode, Z80Simulator, CYCLES_PER_FRAME,
    DOTS_PER_SCANLINE, LCD_HEIGHT, LCD_WIDTH, OAM_SEARCH_DOTS, OAM_SIZE, REG_IE, REG_IF,
    VECTOR_STAT, VECTOR_VBLANK,
};
use z80_simulator::opcodes::{EI, HALT};

fn write_solid_tile(ppu: &mut GameBoyPpu, tile_idx: u16, color_id: u8) {
    let lo = if (color_id & 1) != 0 { 0xFF } else { 0x00 };
    let hi = if (color_id & 2) != 0 { 0xFF } else { 0x00 };
    let base = tile_idx * 16;
    for row in 0..8 {
        ppu.ppu_write_vram_direct(base + row * 2, lo).unwrap();
        ppu.ppu_write_vram_direct(base + row * 2 + 1, hi).unwrap();
    }
}

fn write_oam_sprite(ppu: &mut GameBoyPpu, idx: usize, y: u8, x: u8, tile: u8, flags: u8) {
    let base = (idx * 4) as u16;
    ppu.ppu_write_oam_direct(base, y).unwrap();
    ppu.ppu_write_oam_direct(base + 1, x).unwrap();
    ppu.ppu_write_oam_direct(base + 2, tile).unwrap();
    ppu.ppu_write_oam_direct(base + 3, flags).unwrap();
}

#[test]
fn test_compact_stack_size_and_warrant_ops() {
    assert!(
        size_of::<GameBoyPpu>() <= 8192,
        "GameBoyPpu stack size {} exceeds 8192 B",
        size_of::<GameBoyPpu>()
    );

    assert_eq!(validate_step_budget(0), Ok(true));
    assert_eq!(validate_step_budget(70_224), Ok(true));
    assert_eq!(validate_step_budget(1_000_000), Ok(true));
    assert!(validate_step_budget(1_000_001).is_err());

    assert_eq!(validate_ppu_timing(0, 0, 2), Ok(true));
    assert_eq!(validate_ppu_timing(144, 0, 1), Ok(true));
    assert!(validate_ppu_timing(154, 0, 1).is_err());
    assert!(validate_ppu_timing(0, 456, 0).is_err());
    assert!(validate_ppu_timing(144, 0, 0).is_err());
    assert!(validate_ppu_timing(10, 0, 1).is_err());

    assert_eq!(compute_mode3_dots(0, 0, false), Ok(172));
    assert_eq!(compute_mode3_dots(7, 10, true), Ok(245));
    assert!(compute_mode3_dots(8, 0, false).is_err());
    assert!(compute_mode3_dots(0, 11, false).is_err());

    assert_eq!(advance_scanline_ly(143), Ok(144));
    assert_eq!(advance_scanline_ly(153), Ok(0));
    assert!(advance_scanline_ly(154).is_err());

    assert_eq!(window_triggers_on_line(true, true, 10, 10, 7), Ok(true));
    assert_eq!(window_triggers_on_line(true, true, 10, 0, 167), Ok(false));
    assert_eq!(window_triggers_on_line(true, true, 10, 144, 7), Ok(false));
    assert_eq!(window_triggers_on_line(false, true, 10, 0, 7), Ok(false));
}

#[test]
fn test_scanline_modes_and_frame_geometry() {
    let mut ppu = GameBoyPpu::new_ppu();
    assert_eq!(ppu.current_ly(), 0);
    assert_eq!(ppu.current_dot(), 0);
    assert_eq!(ppu.current_mode(), PpuMode::OamSearch);
    assert_eq!(ppu.ppu_mmio_read(0xFF41).unwrap() & 0x80, 0x80);

    // 79 dots -> still Mode 2
    ppu.ppu_step_cycles(79).unwrap();
    assert_eq!(ppu.current_mode(), PpuMode::OamSearch);
    assert_eq!(ppu.current_dot(), 79);

    // +1 dot (80) -> Mode 3
    ppu.ppu_step_cycles(1).unwrap();
    assert_eq!(ppu.current_mode(), PpuMode::PixelTransfer);
    assert_eq!(ppu.current_dot(), OAM_SEARCH_DOTS);

    // +172 dots (252) -> Mode 0 HBlank
    ppu.ppu_step_cycles(172).unwrap();
    assert_eq!(ppu.current_mode(), PpuMode::HBlank);
    assert_eq!(ppu.current_dot(), 252);

    // Finish scanline 0 (456 - 252 = 204 dots) -> LY=1, Mode 2
    ppu.ppu_step_cycles(u64::from(DOTS_PER_SCANLINE) - 252)
        .unwrap();
    assert_eq!(ppu.current_ly(), 1);
    assert_eq!(ppu.current_dot(), 0);
    assert_eq!(ppu.current_mode(), PpuMode::OamSearch);

    // Step remaining 143 visible scanlines to hit VBlank (LY=144)
    let out = ppu
        .ppu_step_cycles(143 * u64::from(DOTS_PER_SCANLINE))
        .unwrap();
    assert!(out.vblank_triggered);
    assert_eq!(out.frames_completed, 1);
    assert_eq!(ppu.current_ly(), 144);
    assert_eq!(ppu.current_mode(), PpuMode::VBlank);

    // Finish VBlank (10 scanlines = 4560 dots) -> wraps to LY=0, Mode 2, 70,224 total cycles
    ppu.ppu_step_cycles(10 * u64::from(DOTS_PER_SCANLINE))
        .unwrap();
    assert_eq!(ppu.current_ly(), 0);
    assert_eq!(ppu.current_dot(), 0);
    assert_eq!(ppu.current_mode(), PpuMode::OamSearch);
    assert_eq!(ppu.total_cycles_executed(), u64::from(CYCLES_PER_FRAME));
}

#[test]
fn test_stat_irq_blocking_and_lcd_off_reset() {
    let mut ppu = GameBoyPpu::new_ppu();
    // Enable Mode 0 (0x08), Mode 2 (0x20), and LYC==LY (0x40)
    ppu.ppu_mmio_write(0xFF45, 1).unwrap();
    ppu.ppu_mmio_write(0xFF41, 0x68).unwrap();
    // At LY=0, dot=0, Mode 2 is active -> STAT IRQ already fired on write
    assert!(ppu.take_stat_irq());
    assert!(ppu.stat_irq_line_active());

    // Step to Mode 3 -> STAT line drops (since Mode 3 is not enabled and LY=0 != LYC=1)
    ppu.ppu_step_cycles(80).unwrap();
    assert!(!ppu.stat_irq_line_active());

    // Step to Mode 0 (HBlank) -> rising edge fires STAT IRQ
    let out_m0 = ppu.ppu_step_cycles(172).unwrap();
    assert!(out_m0.stat_triggered);
    assert!(ppu.take_stat_irq());

    // Finish scanline 0 -> LY=1, Mode 2 AND LYC==LY=1 both active simultaneously.
    // Because Mode 0 kept stat_irq_line=true through dot 455 and Mode 2/LYC keep it true at LY=1 dot=0,
    // STAT blocking prevents a second rising edge!
    let out_next = ppu.ppu_step_cycles(204).unwrap();
    assert_eq!(ppu.current_ly(), 1);
    assert!(!out_next.stat_triggered);
    assert!(!ppu.take_stat_irq());

    // Verify LY is read-only
    ppu.ppu_mmio_write(0xFF44, 99).unwrap();
    assert_eq!(ppu.ppu_mmio_read(0xFF44).unwrap(), 1);

    // Turn LCD off (LCDC.7 = 0) -> resets LY=0, Mode=0, unlocks VRAM/OAM, blanks shades
    ppu.ppu_mmio_write(0xFF40, 0x11).unwrap();
    assert_eq!(ppu.current_ly(), 0);
    assert_eq!(ppu.current_dot(), 0);
    assert_eq!(ppu.current_mode(), PpuMode::HBlank);
    assert_eq!(ppu.ppu_mmio_read(0xFF41).unwrap() & 0x03, 0);
    assert!(ppu.frame_shades_slice().iter().all(|&s| s == 0));
}

#[test]
fn test_vram_oam_mode_locking() {
    let mut ppu = GameBoyPpu::new_ppu();
    ppu.ppu_write_vram_direct(0x0010, 0xAB).unwrap();
    ppu.ppu_write_oam_direct(0x0004, 0xCD).unwrap();

    // Mode 2 (OAM Search): OAM locked (0xFF), VRAM open
    assert_eq!(ppu.current_mode(), PpuMode::OamSearch);
    assert_eq!(ppu.ppu_cpu_read(0xFE04).unwrap(), 0xFF);
    ppu.ppu_cpu_write(0xFE04, 0x12).unwrap();
    assert_eq!(ppu.ppu_read_oam_direct(0x0004).unwrap(), 0xCD);
    assert_eq!(ppu.ppu_cpu_read(0x8010).unwrap(), 0xAB);

    // Mode 3 (Pixel Transfer): both VRAM and OAM locked
    ppu.ppu_step_cycles(80).unwrap();
    assert_eq!(ppu.current_mode(), PpuMode::PixelTransfer);
    assert_eq!(ppu.ppu_cpu_read(0x8010).unwrap(), 0xFF);
    assert_eq!(ppu.ppu_cpu_read(0xFE04).unwrap(), 0xFF);
    ppu.ppu_cpu_write(0x8010, 0x55).unwrap();
    assert_eq!(ppu.ppu_read_vram_direct(0x0010).unwrap(), 0xAB);

    // Mode 0 (HBlank): both unlocked
    ppu.ppu_step_cycles(172).unwrap();
    assert_eq!(ppu.current_mode(), PpuMode::HBlank);
    assert_eq!(ppu.ppu_cpu_read(0x8010).unwrap(), 0xAB);
    assert_eq!(ppu.ppu_cpu_read(0xFE04).unwrap(), 0xCD);
}

#[test]
fn test_bg_scrolling_signed_tiles_and_window_counter() {
    let mut ppu = GameBoyPpu::new_ppu();
    // In $8800 signed mode (base 0x1000 in VRAM):
    // tile 1 -> 0x1010 (slot 257), tile 2 -> 0x1020 (slot 258), tile -1 (255) -> 0x0FF0 (slot 255)
    write_solid_tile(&mut ppu, 257, 1);
    write_solid_tile(&mut ppu, 258, 2);
    write_solid_tile(&mut ppu, 255, 3);

    // Fill $9800 BG map with tile 1, except tile (1, 1) = tile 255
    for i in 0..1024u16 {
        ppu.ppu_write_vram_direct(0x1800 + i, 1).unwrap();
    }
    ppu.ppu_write_vram_direct(0x1800 + 32 + 1, 255).unwrap();

    // Fill $9C00 Window map with tile 2
    for i in 0..1024u16 {
        ppu.ppu_write_vram_direct(0x1C00 + i, 2).unwrap();
    }

    // Use $8800 signed tile data (LCDC.4 = 0), BG map $9800 (bit 3 = 0),
    // Window map $9C00 (bit 6 = 1), Window enabled (bit 5 = 1), LCD on + BG on
    // LCDC = 0x80 | 0x40 | 0x20 | 0x01 = 0xE1
    ppu.ppu_mmio_write(0xFF40, 0xE1).unwrap();
    ppu.ppu_mmio_write(0xFF42, 8).unwrap(); // SCY = 8 -> LY=0 samples map row 1
    ppu.ppu_mmio_write(0xFF43, 8).unwrap(); // SCX = 8 -> X=0 samples map col 1 -> tile 255 (shade 3)
    ppu.ppu_mmio_write(0xFF4A, 10).unwrap(); // WY = 10
    ppu.ppu_mmio_write(0xFF4B, 87).unwrap(); // WX = 87 -> screen X = 80

    ppu.ppu_step_frame().unwrap();

    // At LY=0, Window has not started -> BG shows tile 255 (shade 3) at x=0, tile 1 (shade 1) at x=80
    assert_eq!(ppu.shade_at(0, 0).unwrap(), 3);
    assert_eq!(ppu.shade_at(80, 0).unwrap(), 1);
    // At LY=10, Window starts at x=80 -> tile 2 (shade 2), while x=0 still shows BG tile 1 (shade 1)
    assert_eq!(ppu.shade_at(0, 10).unwrap(), 1);
    assert_eq!(ppu.shade_at(80, 10).unwrap(), 2);
    // Window line counter incremented only for LY=10..=143 (134 lines), reset at LY=0 of next frame?
    // At end of ppu_step_frame, LY wrapped to 0 so window_line_counter reset to 0;
    // step to LY=20 to check window_line_counter == 10!
    ppu.ppu_step_cycles(20 * u64::from(DOTS_PER_SCANLINE))
        .unwrap();
    assert_eq!(ppu.current_window_line_counter(), 10);

    // With WX=167 (offscreen), window_line_counter must NOT increment
    ppu.ppu_mmio_write(0xFF4B, 167).unwrap();
    ppu.ppu_step_cycles(5 * u64::from(DOTS_PER_SCANLINE))
        .unwrap();
    assert_eq!(ppu.current_window_line_counter(), 10);
}

#[test]
fn test_sprites_10_limit_x_priority_flips_and_8x16() {
    let mut ppu = GameBoyPpu::new_ppu();
    // BG tile 0 = color 0 (white)
    write_solid_tile(&mut ppu, 0, 0);

    // Tile 2: top-left pixel (0,0) = color 3, rest = color 0 (8x16 top = tile 2, bottom = tile 3)
    ppu.ppu_write_vram_direct(2 * 16, 0x80).unwrap();
    ppu.ppu_write_vram_direct(2 * 16 + 1, 0x80).unwrap();
    write_solid_tile(&mut ppu, 3, 2);

    // Tile 4 & 5 (for 8x16 Sprite 1): top = color 1, bottom = color 2
    write_solid_tile(&mut ppu, 4, 1);
    write_solid_tile(&mut ppu, 5, 2);

    // Tile 6 & 7 (for 8x16 Sprite 2): top = color 3, bottom = color 3
    write_solid_tile(&mut ppu, 6, 3);
    write_solid_tile(&mut ppu, 7, 3);

    // Sprite 0: X=20 (screen x=12), Y=16 (screen y=0), tile 2, X-flip (0x20) + OBP1 (0x10)
    // Sprite 1 at smaller X=16 (screen x=8) with tile 4 (color 1)
    // Sprite 2 at same X=16 (screen x=8) with tile 6 (color 3) -> Sprite 1 wins by OAM index!
    write_oam_sprite(&mut ppu, 0, 16, 20, 2, 0x30);
    write_oam_sprite(&mut ppu, 1, 16, 16, 4, 0x00);
    write_oam_sprite(&mut ppu, 2, 16, 16, 6, 0x00);

    // Add 9 more sprites on scanline 0 (indices 3..12 -> total 12 sprites -> 10 limit + overflow!)
    for i in 3..12 {
        write_oam_sprite(&mut ppu, i, 16, (40 + i * 8) as u8, 4, 0x00);
    }

    // Enable LCD + BG + OBJ + 8x16 (LCDC = 0x80 | 0x10 | 0x04 | 0x02 | 0x01 = 0x97)
    ppu.ppu_mmio_write(0xFF40, 0x97).unwrap();
    ppu.ppu_mmio_write(0xFF48, 0xE4).unwrap(); // OBP0: 1->1, 2->2, 3->3
    ppu.ppu_mmio_write(0xFF49, 0x90).unwrap(); // OBP1: 3->2

    // Step 1 scanline (LY=0)
    ppu.ppu_step_cycles(u64::from(DOTS_PER_SCANLINE)).unwrap();

    // Sprite 0 (X-flipped tile 2) puts pixel at x = 12 + 7 = 19, mapped via OBP1 (3 -> 2)
    assert_eq!(ppu.shade_at(19, 0).unwrap(), 2);
    // Overlapping Sprite 1 and Sprite 2 at x=8: Sprite 1 has lower OAM index -> shade 1
    assert_eq!(ppu.shade_at(8, 0).unwrap(), 1);
    // 10-sprite limit dropped sprites 10 and 11 (x = 40+10*8 - 8 = 112, 120)
    assert_eq!(ppu.shade_at(112, 0).unwrap(), 0);
    // 8x16 bottom half of Sprite 1 (tile 4|1 = tile 5) at y=8, x=8 -> shade 2!
    ppu.ppu_step_cycles(8 * u64::from(DOTS_PER_SCANLINE))
        .unwrap();
    assert_eq!(ppu.shade_at(8, 8).unwrap(), 2);
}

#[test]
fn test_palette_blit_and_hard_reset() {
    let mut ppu = GameBoyPpu::new_ppu();
    write_solid_tile(&mut ppu, 1, 3);
    ppu.ppu_write_vram_direct(0x1800, 1).unwrap();
    ppu.ppu_step_frame().unwrap();

    let mut container = PixelContainer::new(u32::from(LCD_WIDTH), u32::from(LCD_HEIGHT));
    let written = ppu
        .ppu_blit_to_container(DmgPalettePreset::DmgGreen, &mut container)
        .unwrap();
    assert_eq!(written, usize::from(LCD_WIDTH) * usize::from(LCD_HEIGHT));
    assert_eq!(container.pixel_at(0, 0), (15, 56, 15, 255));
    assert_eq!(container.pixel_at(8, 0), (155, 188, 15, 255));

    ppu.ppu_blit_to_container(DmgPalettePreset::DmgGrey, &mut container)
        .unwrap();
    assert_eq!(container.pixel_at(0, 0), (0, 0, 0, 255));
    assert_eq!(container.pixel_at(8, 0), (255, 255, 255, 255));

    ppu.ppu_hard_reset();
    assert_eq!(ppu.total_cycles_executed(), 0);
    assert_eq!(ppu.total_frames_completed(), 0);
    assert!(ppu.frame_shades_slice().iter().all(|&s| s == 0));
}

#[test]
fn test_z80_bridge_mmio_dma_and_interrupt_vectors() {
    let mut ppu = GameBoyPpu::new_ppu();
    let mut cpu = Z80Simulator::new(65536);
    cpu.regs.sp = 0xFFFE;

    // Load 160-byte OAM payload at CPU page 0xC0 ($C000)
    for i in 0..OAM_SIZE {
        cpu.mem.write_byte(0xC000 + i, (i as u8).wrapping_add(1));
    }
    bridge_oam_dma_from_cpu(&mut ppu, &mut cpu, 0xC0).unwrap();
    assert_eq!(ppu.ppu_read_oam_direct(0).unwrap(), 1);
    assert_eq!(ppu.ppu_read_oam_direct(159).unwrap(), 160);
    assert_eq!(bridge_ppu_read(&ppu, &cpu, 0xFF46), 0xC0);

    // Write BGP via bridge_ppu_write and verify
    bridge_ppu_write(&mut ppu, &mut cpu, 0xFF47, 0x1B).unwrap();
    assert_eq!(bridge_ppu_read(&ppu, &cpu, 0xFF47), 0x1B);

    // Program: EI; HALT at 0x0100, enable VBlank + STAT in IE ($FFFF = 0x03)
    cpu.mem.write_byte(0x0100, EI);
    cpu.mem.write_byte(0x0101, HALT);
    cpu.pc = 0x0100;
    cpu.mem.write_byte(usize::from(REG_IE), 0x03);

    // Step EI, then HALT
    bridge_step_instruction(&mut ppu, &mut cpu, 4).unwrap();
    let halt_out = bridge_step_instruction(&mut ppu, &mut cpu, 4).unwrap();
    assert!(cpu.halted);
    assert_eq!(halt_out.dispatched_interrupt, None);

    // Step PPU until VBlank (144 scanlines) and sync + dispatch -> jumps to $0040!
    ppu.ppu_step_cycles(u64::from(CYCLES_PER_FRAME) - 4560)
        .unwrap();
    bridge_sync_ppu_to_cpu(&mut ppu, &mut cpu);
    let irq = bridge_dispatch_interrupt(&mut cpu);
    assert_eq!(irq, Some(GameBoyInterrupt::VBlank));
    assert_eq!(cpu.pc, VECTOR_VBLANK);
    assert!(!cpu.halted);
    assert!(!cpu.iff1);

    // Verify STAT vector ($0048) dispatch when only STAT bit 1 is pending
    cpu.iff1 = true;
    cpu.pc = 0x0200;
    cpu.mem.write_byte(usize::from(REG_IF), 0x02);
    let stat_irq = bridge_dispatch_interrupt(&mut cpu);
    assert_eq!(stat_irq, Some(GameBoyInterrupt::Stat));
    assert_eq!(cpu.pc, VECTOR_STAT);
}

#[test]
fn test_sprite_bg_priority_y_flip_transparent_passthrough_and_lcdc0() {
    let mut ppu = GameBoyPpu::new_ppu();
    // BG tile 1: top half (rows 0..3) color 0, bottom half (rows 4..7) color 2
    for row in 0..4u16 {
        ppu.ppu_write_vram_direct(16 + row * 2, 0x00).unwrap();
        ppu.ppu_write_vram_direct(16 + row * 2 + 1, 0x00).unwrap();
    }
    for row in 4..8u16 {
        ppu.ppu_write_vram_direct(16 + row * 2, 0x00).unwrap();
        ppu.ppu_write_vram_direct(16 + row * 2 + 1, 0xFF).unwrap();
    }
    ppu.ppu_write_vram_direct(0x1800, 1).unwrap();

    // Sprite tile 2: row 0 = color 3, rows 1..7 = color 0 (transparent)
    ppu.ppu_write_vram_direct(2 * 16, 0xFF).unwrap();
    ppu.ppu_write_vram_direct(2 * 16 + 1, 0xFF).unwrap();

    // Sprite tile 3: solid color 1
    write_solid_tile(&mut ppu, 3, 1);

    // Sprite 0 at (x=0, y=0): tile 2 with Y-flip (0x40) + BG priority (0x80) -> flags = 0xC0
    // Row 0 of tile 2 moves to y=7 (where BG is color 2 != 0), so BG wins over Sprite 0!
    // At y=0..6, Sprite 0 is transparent, so Sprite 1 (at same X, tile 3) shows through!
    write_oam_sprite(&mut ppu, 0, 16, 8, 2, 0xC0);
    write_oam_sprite(&mut ppu, 1, 16, 8, 3, 0x00);

    // Enable LCD + BG + OBJ (8x8): LCDC = 0x93
    ppu.ppu_mmio_write(0xFF40, 0x93).unwrap();
    ppu.ppu_step_cycles(8 * u64::from(DOTS_PER_SCANLINE))
        .unwrap();

    // y=0: Sprite 0 transparent -> Sprite 1 (color 1) shows through
    assert_eq!(ppu.shade_at(0, 0).unwrap(), 1);
    // y=7: Sprite 0 opaque (color 3) has BG-over-OBJ priority, BG is color 2 != 0 -> BG (2) wins!
    // Wait: Sprite 0 also blocks Sprite 1 at y=7? No, Sprite 0 is opaque at y=7 so Sprite 0 is chosen
    // over Sprite 1, and then hidden_by_bg shows BG color 2!
    assert_eq!(ppu.shade_at(0, 7).unwrap(), 2);

    // Disable BG/Window (LCDC.0 = 0): BG blanks to shade 0, Sprite 0 is no longer hidden at y=7
    ppu.ppu_mmio_write(0xFF40, 0x92).unwrap();
    ppu.ppu_step_frame().unwrap();
    assert_eq!(ppu.shade_at(0, 7).unwrap(), 3);
    assert_eq!(ppu.shade_at(20, 7).unwrap(), 0);
}
