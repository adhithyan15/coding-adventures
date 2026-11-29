//! # Conformance & Hardware Accuracy Suite for `sim-nes-ppu` (`GAME27a`)
//!
//! Verifies Ricoh 2C02 NTSC frame geometry, odd-frame cycle skip, VBlank &
//! edge-triggered NMI (including `$2002` dot 0/1 race suppression and mid-VBlank
//! enable), Loopy scrolling (`v`, `t`, `fine_x`, `w`), MMIO `$2000`–`$2007` +
//! `$4014` OAM DMA, VRAM mirroring modes, palette RAM backdrop aliasing,
//! greyscale/RGB emphasis, CHR A12 rising-edge hook, 64-sprite OAM +
//! `SPRITE_OVERFLOW` + pixel-accurate Sprite 0 hit, Warrant state parity, and
//! `mos6502-simulator` bridge execution.

use mos6502_simulator::opcodes::BRK_OPCODE;
use mos6502_simulator::Mos6502Simulator;
use palette_indexed::PixelContainer;
use sim_nes_ppu::bridge_6502::{
    bridge_oam_dma_from_cpu, bridge_ppu_read, bridge_ppu_write, bridge_run_instructions,
    bridge_trigger_nmi,
};
use sim_nes_ppu::{
    apply_color_emphasis, build_master_palette, mask_palette_address, mask_palette_index,
    master_palette_entry, step_one_dot, validate_ppu_state, validate_step_budget, FlatChrRam,
    MirroringMode, Ppu2C02, PpuError, DOTS_PER_SCANLINE, FRAME_PIXEL_COUNT, FRAME_RGBA_BYTES,
    MAX_STEP_DOTS, OPEN_BUS_DECAY_DOTS, PRERENDER_SCANLINE, SCREEN_HEIGHT, SCREEN_WIDTH,
    VBLANK_SCANLINE,
};

fn write_chr_solid_tile(chr: &mut FlatChrRam, table_base: u16, tile: u8, plane0: u8, plane1: u8) {
    let base = table_base + (tile as u16) * 16;
    for row in 0..8u16 {
        chr.chr_ram_write_byte(base + row, plane0);
        chr.chr_ram_write_byte(base + 8 + row, plane1);
    }
}

#[test]
fn ntsc_frame_geometry_and_odd_frame_cycle_skip() {
    let mut ppu = Box::new(Ppu2C02::new_ppu(MirroringMode::Horizontal));
    let mut chr = FlatChrRam::new_chr_ram();

    // Frame 0 (even): 262 * 341 = 89,342 dots even with rendering enabled.
    ppu.ppu_mmio_write(0x2001, 0x18, &mut chr);
    let r0 = ppu.ppu_step_frame(&mut chr).unwrap();
    assert_eq!(r0.dots_executed, 89_342);
    assert_eq!(r0.frames_completed, 1);
    assert!(ppu.ppu_is_odd_frame());
    assert_eq!(ppu.ppu_scanline(), 0);
    assert_eq!(ppu.ppu_dot(), 0);

    // Frame 1 (odd) with rendering enabled skips scanline 261 dot 340 -> 89,341 dots.
    let r1 = ppu.ppu_step_frame(&mut chr).unwrap();
    assert_eq!(r1.dots_executed, 89_341);
    assert_eq!(r1.frames_completed, 2);
    assert!(!ppu.ppu_is_odd_frame());

    // Frame 3 (odd) with rendering disabled does NOT skip dot 340 -> 89,342 dots.
    let _ = ppu.ppu_step_frame(&mut chr).unwrap(); // frame 2 (even) -> now odd
    assert!(ppu.ppu_is_odd_frame());
    ppu.ppu_mmio_write(0x2001, 0x00, &mut chr);
    let r3 = ppu.ppu_step_frame(&mut chr).unwrap();
    assert_eq!(r3.dots_executed, 89_342);
}

#[test]
fn vblank_flags_nmi_edges_and_dot_0_1_race_suppression() {
    let mut ppu = Box::new(Ppu2C02::new_ppu(MirroringMode::Horizontal));
    let mut chr = FlatChrRam::new_chr_ram();

    // Enable NMI ($2000 bit 7)
    ppu.ppu_mmio_write(0x2000, 0x80, &mut chr);

    // Advance to scanline 241, dot 1 (just before dot 1 executes).
    let dots_to_241_1 = (VBLANK_SCANLINE as u32) * (DOTS_PER_SCANLINE as u32) + 1;
    let r_pre = ppu.ppu_step_dots(dots_to_241_1, &mut chr).unwrap();
    assert!(!r_pre.vblank);
    assert_eq!(r_pre.nmi_edges, 0);

    // Executing dot 1 at scanline 241 raises VBlank and emits NMI edge.
    let r_set = ppu.ppu_step_dots(1, &mut chr).unwrap();
    assert!(r_set.vblank);
    assert_eq!(r_set.nmi_edges, 1);
    assert!(ppu.ppu_take_nmi());
    assert!(!ppu.ppu_take_nmi());

    // Mid-VBlank toggle of PPUCTRL.nmi_enable (1 -> 0 -> 1) emits another NMI edge!
    ppu.ppu_mmio_write(0x2000, 0x00, &mut chr);
    assert!(!ppu.ppu_nmi_pending());
    ppu.ppu_mmio_write(0x2000, 0x80, &mut chr);
    assert!(ppu.ppu_take_nmi());

    // Advance to pre-render scanline 261 dot 1 -> clears VBlank.
    let to_261_2 =
        ((PRERENDER_SCANLINE as u32) * (DOTS_PER_SCANLINE as u32) + 2) - (dots_to_241_1 + 1);
    let r_clr = ppu.ppu_step_dots(to_261_2, &mut chr).unwrap();
    assert!(!r_clr.vblank);

    // Finish frame 0.
    let _ = ppu.ppu_step_frame(&mut chr).unwrap();

    // Race suppression test 1: reading $2002 at scanline 241 dot 0 suppresses VBlank & NMI!
    let dots_to_241_0 = (VBLANK_SCANLINE as u32) * (DOTS_PER_SCANLINE as u32);
    ppu.ppu_hard_reset();
    ppu.ppu_mmio_write(0x2000, 0x80, &mut chr);
    ppu.ppu_step_dots(dots_to_241_0, &mut chr).unwrap();
    let status_dot0 = ppu.ppu_mmio_read(0x2002, &mut chr);
    assert_eq!(status_dot0 & 0x80, 0);
    let r_after0 = ppu.ppu_step_dots(5, &mut chr).unwrap();
    assert!(!r_after0.vblank);
    assert_eq!(r_after0.nmi_edges, 0);
    assert!(!ppu.ppu_nmi_pending());

    // Race suppression test 2: reading $2002 at scanline 241 dot 1 suppresses NMI!
    ppu.ppu_hard_reset();
    ppu.ppu_mmio_write(0x2000, 0x80, &mut chr);
    ppu.ppu_step_dots(dots_to_241_1, &mut chr).unwrap();
    let _ = ppu.ppu_mmio_read(0x2002, &mut chr);
    let r_after1 = ppu.ppu_step_dots(5, &mut chr).unwrap();
    assert!(!r_after1.vblank);
    assert_eq!(r_after1.nmi_edges, 0);
    assert!(!ppu.ppu_nmi_pending());
}

#[test]
fn loopy_scrolling_and_mmio_register_semantics() {
    let mut ppu = Box::new(Ppu2C02::new_ppu(MirroringMode::Vertical));
    let mut chr = FlatChrRam::new_chr_ram();

    // $2000 bits 0..1 set t nametable bits 10..11
    ppu.ppu_mmio_write(0x2000, 0x03, &mut chr);
    assert_eq!(ppu.ppu_temp_addr() & 0x0C00, 0x0C00);

    // $2005 first write: coarse X = 13 (109 >> 3), fine X = 5 (109 & 7), w = true
    ppu.ppu_mmio_write(0x2005, 109, &mut chr);
    assert!(ppu.ppu_write_latch());
    assert_eq!(ppu.ppu_fine_x(), 5);
    assert_eq!(ppu.ppu_temp_addr() & 0x001F, 13);

    // $2005 second write: coarse Y = 23 (189 >> 3), fine Y = 5 (189 & 7), w = false
    ppu.ppu_mmio_write(0x2005, 189, &mut chr);
    assert!(!ppu.ppu_write_latch());
    assert_eq!((ppu.ppu_temp_addr() >> 5) & 0x1F, 23);
    assert_eq!((ppu.ppu_temp_addr() >> 12) & 0x07, 5);

    // $2002 read clears write latch w and preserves low 5 bits of open bus
    ppu.ppu_mmio_write(0x2005, 0x1B, &mut chr);
    assert!(ppu.ppu_write_latch());
    let status = ppu.ppu_mmio_read(0x2002, &mut chr);
    assert!(!ppu.ppu_write_latch());
    assert_eq!(status & 0x1F, 0x1B);

    // $2006 two-write updates t and copies t -> v on 2nd write
    ppu.ppu_mmio_write(0x2006, 0x21, &mut chr);
    assert!(ppu.ppu_write_latch());
    ppu.ppu_mmio_write(0x2006, 0x05, &mut chr);
    assert!(!ppu.ppu_write_latch());
    assert_eq!(ppu.ppu_vram_addr(), 0x2105);

    // Write via mirrored $2007 ($3FF7 & 7 == 7), read back via 1-byte delay buffer
    ppu.ppu_mmio_write(0x3FF7, 0x42, &mut chr);
    ppu.ppu_mmio_write(0x2007, 0x99, &mut chr);
    assert_eq!(ppu.ppu_vram_addr(), 0x2107);

    // Reset v to $2105 and read: first read returns stale buffer, 2nd returns 0x42, 3rd returns 0x99
    ppu.ppu_mmio_write(0x2006, 0x21, &mut chr);
    ppu.ppu_mmio_write(0x2006, 0x05, &mut chr);
    let _stale = ppu.ppu_mmio_read(0x2007, &mut chr);
    assert_eq!(ppu.ppu_mmio_read(0x2007, &mut chr), 0x42);
    assert_eq!(ppu.ppu_mmio_read(0x2007, &mut chr), 0x99);

    // Palette RAM ($3F00-$3F1F) reads immediately and refreshes buffer from mirrored nametable!
    ppu.ppu_write_ciram(0x2F01, 0x77);
    ppu.ppu_mmio_write(0x2006, 0x3F, &mut chr);
    ppu.ppu_mmio_write(0x2006, 0x01, &mut chr);
    ppu.ppu_mmio_write(0x2007, 0x2A, &mut chr);
    ppu.ppu_mmio_write(0x2006, 0x3F, &mut chr);
    ppu.ppu_mmio_write(0x2006, 0x01, &mut chr);
    let pal_read = ppu.ppu_mmio_read(0x2007, &mut chr);
    assert_eq!(pal_read & 0x3F, 0x2A);
    // Next non-palette read should return the refreshed buffer byte (0x77 from $2F01)!
    ppu.ppu_mmio_write(0x2006, 0x20, &mut chr);
    ppu.ppu_mmio_write(0x2006, 0x00, &mut chr);
    assert_eq!(ppu.ppu_mmio_read(0x2007, &mut chr), 0x77);

    // Coarse-X wrap & fine-Y wrap via rendering ticks:
    // $2006 first write clears bit 14 (`t` bit 14 = 0), so 0x73BF masks to 0x33BF (`fine_y = 3`).
    // To load `fine_y = 7, coarse_y = 29, coarse_x = 31` (`0x73BF`), use $2005 (sets fine_y=7)
    // followed by pre-render vertical reload or $2006/$2005 split!
    ppu.ppu_hard_reset();
    ppu.ppu_mmio_write(0x2001, 0x08, &mut chr);
    // Use $2005 write 1 (coarseX=31) + write 2 (coarseY=29, fineY=7 => 29*8 + 7 = 239)
    ppu.ppu_mmio_write(0x2005, 31 << 3, &mut chr);
    ppu.ppu_mmio_write(0x2005, 239, &mut chr);
    assert_eq!(ppu.ppu_temp_addr(), 0x73BF);
    // Advance to pre-render scanline 261 dot 305 so vertical t->v copies 0x73BF into v
    ppu.ppu_step_dots(261 * 341 + 281, &mut chr).unwrap();
    assert_eq!(ppu.ppu_vram_addr() & 0x7BE0, 0x73A0);
    // Also verify $2006 two-write masks bit 14 to 0 (0x73BF -> 0x33BF) and coarse-X wrap 31->0 toggles bit 10
    ppu.ppu_hard_reset();
    ppu.ppu_mmio_write(0x2001, 0x08, &mut chr);
    ppu.ppu_mmio_write(0x2006, 0x73, &mut chr);
    ppu.ppu_mmio_write(0x2006, 0xBF, &mut chr);
    assert_eq!(ppu.ppu_vram_addr(), 0x33BF);
    // Step 9 dots (dot 8 increments coarseX 31 -> 0 and toggles bit 10)
    ppu.ppu_step_dots(9, &mut chr).unwrap();
    assert_eq!(ppu.ppu_vram_addr() & 0x041F, 0x0400);
    // Step to dot 257 (dot 256 increments fineY 3 -> 4)
    ppu.ppu_step_dots(257 - 9, &mut chr).unwrap();
    assert_eq!(ppu.ppu_vram_addr() & 0x7000, 0x4000);
    // Dot 257 reloads horizontal bits from t -> v
    ppu.ppu_step_dots(1, &mut chr).unwrap();
    assert_eq!(ppu.ppu_vram_addr() & 0x041F, ppu.ppu_temp_addr() & 0x041F);
}

#[test]
fn open_bus_decay_and_oam_attribute_masking_and_dma() {
    let mut ppu = Box::new(Ppu2C02::new_ppu(MirroringMode::Horizontal));
    let mut chr = FlatChrRam::new_chr_ram();

    // Write 0xFF to $2003 (OAMADDR), then $2004 write at byte 2 masks bits 2..4 (0xE3)
    ppu.ppu_mmio_write(0x2003, 0x02, &mut chr);
    ppu.ppu_mmio_write(0x2004, 0xFF, &mut chr);
    ppu.ppu_mmio_write(0x2003, 0x02, &mut chr);
    assert_eq!(ppu.ppu_mmio_read(0x2004, &mut chr), 0xE3);

    // Open-bus decay: write 0x5A to $2005 (sets open_bus = 0x5A), then advance OPEN_BUS_DECAY_DOTS
    ppu.ppu_mmio_write(0x2005, 0x5A, &mut chr);
    assert_eq!(ppu.ppu_open_bus(), 0x5A);
    let mut remaining = OPEN_BUS_DECAY_DOTS;
    while remaining > 0 {
        let chunk = remaining.min(500_000);
        ppu.ppu_step_dots(chunk, &mut chr).unwrap();
        remaining -= chunk;
    }
    assert_eq!(ppu.ppu_open_bus(), 0x00);

    // $4014 OAM DMA wrapping mod 256 at oam_addr = 0x10 and stall cycles 513/514
    let mut page = [0u8; 256];
    for (i, slot) in page.iter_mut().enumerate() {
        *slot = i as u8;
    }
    ppu.ppu_mmio_write(0x2003, 0x10, &mut chr);
    assert_eq!(ppu.ppu_oam_dma(&page, false), Ok(513));
    assert_eq!(ppu.ppu_oam_dma(&page, true), Ok(514));
    assert_eq!(ppu.ppu_read_oam(0x10), 0x00);
    // Byte 0x12 is offset 2 of sprite 4 -> masked with 0xE3 (0x02 & 0xE3 == 0x02)
    assert_eq!(ppu.ppu_read_oam(0x12), 0x02);
    // Offset 0xFE wraps to OAM slot 0x0E (byte 2 of sprite 3 -> masked with 0xE3)
    assert_eq!(ppu.ppu_read_oam(0x0E), 0xFE & 0xE3);
}

#[test]
fn mirroring_modes_palette_aliasing_greyscale_emphasis_and_container_blit() {
    let mut ppu = Box::new(Ppu2C02::new_ppu(MirroringMode::Horizontal));
    ppu.ppu_write_ciram(0x2005, 0x11);
    assert_eq!(ppu.ppu_read_ciram(0x2405), 0x11);
    ppu.ppu_write_ciram(0x2805, 0x22);
    assert_eq!(ppu.ppu_read_ciram(0x2C05), 0x22);

    ppu.ppu_set_mirroring(MirroringMode::Vertical);
    ppu.ppu_write_ciram(0x2005, 0x33);
    assert_eq!(ppu.ppu_read_ciram(0x2805), 0x33);
    ppu.ppu_write_ciram(0x2405, 0x44);
    assert_eq!(ppu.ppu_read_ciram(0x2C05), 0x44);

    ppu.ppu_set_mirroring(MirroringMode::SingleScreenLower);
    ppu.ppu_write_ciram(0x2005, 0x55);
    assert_eq!(ppu.ppu_read_ciram(0x2C05), 0x55);

    ppu.ppu_set_mirroring(MirroringMode::SingleScreenUpper);
    ppu.ppu_write_ciram(0x2005, 0x66);
    assert_eq!(ppu.ppu_read_ciram(0x2805), 0x66);

    ppu.ppu_set_mirroring(MirroringMode::FourScreen);
    ppu.ppu_write_ciram(0x2005, 0xA1);
    ppu.ppu_write_ciram(0x2405, 0xB2);
    ppu.ppu_write_ciram(0x2805, 0xC3);
    ppu.ppu_write_ciram(0x2C05, 0xD4);
    assert_eq!(ppu.ppu_read_ciram(0x2005), 0xA1);
    assert_eq!(ppu.ppu_read_ciram(0x2405), 0xB2);
    assert_eq!(ppu.ppu_read_ciram(0x2805), 0xC3);
    assert_eq!(ppu.ppu_read_ciram(0x2C05), 0xD4);

    // Palette backdrop aliasing ($3F10/$14/$18/$1C -> $3F00/$04/$08/$0C)
    assert_eq!(mask_palette_address(0x3F10), 0);
    assert_eq!(mask_palette_address(0x3F14), 4);
    assert_eq!(mask_palette_address(0x3F18), 8);
    assert_eq!(mask_palette_address(0x3F1C), 12);
    ppu.ppu_write_palette(0x3F10, 0x21);
    assert_eq!(ppu.ppu_read_palette(0x3F00), 0x21);

    // Greyscale & emphasis + PixelContainer blit
    let mut chr = FlatChrRam::new_chr_ram();
    ppu.ppu_mmio_write(0x2001, 0x21, &mut chr); // Red emphasis + greyscale
    assert_eq!(ppu.ppu_read_palette(0x3F00), 0x20);
    let _ = ppu.ppu_step_frame(&mut chr).unwrap();

    let mut container = PixelContainer::new(SCREEN_WIDTH as u32, SCREEN_HEIGHT as u32);
    ppu.ppu_blit_to_container(&mut container).unwrap();
    let expected = apply_color_emphasis(master_palette_entry(0x20), 0x01);
    assert_eq!(
        container.pixel_at(10, 10),
        (expected[0], expected[1], expected[2], expected[3])
    );

    let master_pal = build_master_palette();
    assert_eq!(master_pal.entry(0x20), Ok(master_palette_entry(0x20)));

    let mut rgba_buf = vec![0u8; FRAME_RGBA_BYTES];
    assert_eq!(
        ppu.ppu_blit_to_rgba_slice(&mut rgba_buf),
        Ok(FRAME_RGBA_BYTES)
    );
    assert_eq!(&rgba_buf[0..4], &expected);
}

#[test]
fn chr_a12_rising_edges_sprites_overflow_and_sprite_0_hit() {
    let mut ppu = Box::new(Ppu2C02::new_ppu(MirroringMode::Horizontal));
    let mut chr = FlatChrRam::new_chr_ram();

    // Tile 1 in BG ($0000) = solid color 1, Tile 2 in Sprite ($1000) = solid color 2
    write_chr_solid_tile(&mut chr, 0x0000, 1, 0xFF, 0x00);
    write_chr_solid_tile(&mut chr, 0x1000, 2, 0x00, 0xFF);

    // Fill nametable 0 with tile 1, backdrop palette 0: color 0=0x0F, color 1=0x11
    for i in 0..960u16 {
        ppu.ppu_write_ciram(0x2000 + i, 1);
    }
    ppu.ppu_write_palette(0x3F00, 0x0F);
    ppu.ppu_write_palette(0x3F01, 0x11);
    ppu.ppu_write_palette(0x3F12, 0x26);

    // Sprite 0 at OAM Y=9 (renders on scanline 10), tile 2, attr=0 (in front), X=20
    ppu.ppu_write_oam(0, 9);
    ppu.ppu_write_oam(1, 2);
    ppu.ppu_write_oam(2, 0x00);
    ppu.ppu_write_oam(3, 20);

    // Enable sprites at $1000, BG at $0000; show BG + sprites + left 8px
    ppu.ppu_mmio_write(0x2000, 0x08, &mut chr);
    ppu.ppu_mmio_write(0x2001, 0x1E, &mut chr);

    // Step through scanline 241 dot 2 (VBlank) where sprite_0_hit & sprite_overflow
    // are latched before pre-render scanline 261 dot 1 clears them!
    let vblank_dots = (VBLANK_SCANLINE as u32) * (DOTS_PER_SCANLINE as u32) + 2;
    let report = ppu.ppu_step_dots(vblank_dots, &mut chr).unwrap();
    assert!(report.vblank);
    assert!(report.sprite_0_hit);
    assert!(!report.sprite_overflow);
    // BG ($0000) + Sprites ($1000) generates >= 240 filtered A12 rising edges per frame!
    assert!(chr.chr_ram_filtered_a12_count() >= 240);
    assert!(ppu.ppu_a12_rising_edges() >= 240);
    assert_eq!(ppu.ppu_frame_indices().len(), FRAME_PIXEL_COUNT);
    // Pixel (20, 10) shows Sprite 0 color (0x26), pixel (19, 10) shows BG color (0x11)
    assert_eq!(ppu.ppu_frame_indices()[10 * SCREEN_WIDTH + 20], 0x26);
    assert_eq!(ppu.ppu_frame_indices()[10 * SCREEN_WIDTH + 19], 0x11);
    // Completing the frame past scanline 261 dot 1 clears sprite_0_hit and vblank
    let end_r = ppu.ppu_step_frame(&mut chr).unwrap();
    assert!(!end_r.sprite_0_hit);
    assert!(!end_r.vblank);

    // Test left-8px clipping prevents Sprite 0 hit when X < 8 and left mask bits are 0
    ppu.ppu_hard_reset();
    ppu.ppu_write_oam(0, 9);
    ppu.ppu_write_oam(1, 2);
    ppu.ppu_write_oam(2, 0x00);
    ppu.ppu_write_oam(3, 0);
    for i in 0..960u16 {
        ppu.ppu_write_ciram(0x2000 + i, 1);
    }
    ppu.ppu_mmio_write(0x2000, 0x08, &mut chr);
    ppu.ppu_mmio_write(0x2001, 0x18, &mut chr); // Left 8px clipped!
    let r_clip = ppu.ppu_step_dots(vblank_dots, &mut chr).unwrap();
    assert!(!r_clip.sprite_0_hit);

    // Test X = 255 never triggers Sprite 0 hit
    ppu.ppu_hard_reset();
    ppu.ppu_write_oam(0, 9);
    ppu.ppu_write_oam(1, 2);
    ppu.ppu_write_oam(2, 0x00);
    ppu.ppu_write_oam(3, 255);
    for i in 0..960u16 {
        ppu.ppu_write_ciram(0x2000 + i, 1);
    }
    ppu.ppu_mmio_write(0x2000, 0x08, &mut chr);
    ppu.ppu_mmio_write(0x2001, 0x1E, &mut chr);
    let r_255 = ppu.ppu_step_dots(vblank_dots, &mut chr).unwrap();
    assert!(!r_255.sprite_0_hit);

    // Test SPRITE_OVERFLOW with 9 sprites on the same scanline
    ppu.ppu_hard_reset();
    for s in 0..9u8 {
        let base = s * 4;
        ppu.ppu_write_oam(base, 20);
        ppu.ppu_write_oam(base + 1, 2);
        ppu.ppu_write_oam(base + 2, 0);
        ppu.ppu_write_oam(base + 3, s * 8);
    }
    ppu.ppu_mmio_write(0x2001, 0x1E, &mut chr);
    let r_ovf = ppu.ppu_step_dots(vblank_dots, &mut chr).unwrap();
    assert!(r_ovf.sprite_overflow);
}

#[test]
fn sprite_8x16_hv_flip_and_bg_priority() {
    let mut ppu = Box::new(Ppu2C02::new_ppu(MirroringMode::Horizontal));
    let mut chr = FlatChrRam::new_chr_ram();

    // BG tile 1 = solid color 1 (palette color 0x12)
    write_chr_solid_tile(&mut chr, 0x0000, 1, 0xFF, 0x00);
    for i in 0..960u16 {
        ppu.ppu_write_ciram(0x2000 + i, 1);
    }
    ppu.ppu_write_palette(0x3F01, 0x12);
    ppu.ppu_write_palette(0x3F12, 0x2A); // sprite color 2
    ppu.ppu_write_palette(0x3F13, 0x30); // sprite color 3

    // 8x16 mode ($2000 bit 5 = 1), tile 0x03 -> bank $1000, tiles 2 (top) and 3 (bottom)
    // Put asymmetric pixel in top-left of tile 2 (row 0, col 0 -> bit 7 = color 2)
    chr.chr_ram_write_byte(0x1028, 0x80); // tile 2 high plane row 0
                                          // Put asymmetric pixel in bottom-right of tile 3 (row 7, col 7 -> bit 0 = color 3)
    chr.chr_ram_write_byte(0x1037, 0x01); // tile 3 low plane row 7
    chr.chr_ram_write_byte(0x103F, 0x01); // tile 3 high plane row 7

    // Sprite 0: 8x16, Y=9 (scanlines 10..25), H-flip + V-flip (0xC0) + behind BG (0x20) = 0xE0
    ppu.ppu_write_oam(0, 9);
    ppu.ppu_write_oam(1, 0x03);
    ppu.ppu_write_oam(2, 0xE0);
    ppu.ppu_write_oam(3, 30);

    ppu.ppu_mmio_write(0x2000, 0x20, &mut chr);
    ppu.ppu_mmio_write(0x2001, 0x1E, &mut chr);

    let vblank_dots = (VBLANK_SCANLINE as u32) * (DOTS_PER_SCANLINE as u32) + 2;
    let r = ppu.ppu_step_dots(vblank_dots, &mut chr).unwrap();
    // Behind-BG sprite 0 STILL triggers Sprite 0 hit!
    assert!(r.sprite_0_hit);
    // And BG pixel wins over behind-BG sprite!
    assert_eq!(ppu.ppu_frame_indices()[10 * SCREEN_WIDTH + 30], 0x12);

    // Disable behind-BG priority (keep H+V flip 0xC0): tile 3 bottom-right flips to top-left (30, 10) = color 3 (0x30)
    let _ = ppu.ppu_step_frame(&mut chr).unwrap();
    ppu.ppu_write_oam(2, 0xC0);
    let _ = ppu.ppu_step_dots(vblank_dots, &mut chr).unwrap();
    assert_eq!(ppu.ppu_frame_indices()[10 * SCREEN_WIDTH + 30], 0x30);
    // And tile 2 top-left flips to bottom-right (37, 25) = color 2 (0x2A)
    assert_eq!(ppu.ppu_frame_indices()[25 * SCREEN_WIDTH + 37], 0x2A);
}

#[test]
fn warrant_timing_state_matches_step_single_dot_across_two_frames() {
    // Verify Ppu2C02 remains compact on stack (< 8 KiB) so sequential debug calls never overflow.
    assert!(std::mem::size_of::<Ppu2C02>() <= 8192);
    assert_eq!(validate_step_budget(MAX_STEP_DOTS), Ok(true));
    assert_eq!(
        validate_step_budget(MAX_STEP_DOTS + 1),
        Err(PpuError::StepBudgetExceeded {
            requested: MAX_STEP_DOTS + 1,
            max: MAX_STEP_DOTS,
        })
    );
    assert_eq!(mask_palette_index(16), Ok(0));
    assert_eq!(mask_palette_index(28), Ok(12));
    assert!(mask_palette_index(32).is_err());

    let mut ppu = Ppu2C02::new_ppu(MirroringMode::Horizontal);
    let mut chr = FlatChrRam::new_chr_ram();
    ppu.ppu_mmio_write(0x2000, 0x80, &mut chr);
    ppu.ppu_mmio_write(0x2001, 0x18, &mut chr);

    // Step across 2 full frames (even + odd = 89,342 + 89,341 = 178,683 dots)
    let total_dots = 89_342 + 89_341;
    for _ in 0..total_dots {
        let snap = ppu.ppu_timing_snapshot();
        assert_eq!(validate_ppu_state(snap), Ok(true));
        let model_next = step_one_dot(snap).unwrap();
        ppu.ppu_step_dots(1, &mut chr).unwrap();
        assert_eq!(ppu.ppu_timing_snapshot(), model_next);
    }
    assert_eq!(ppu.ppu_frame_count(), 2);
}

#[test]
fn bridge_6502_mmio_dma_and_nmi_vector_dispatch() {
    let mut ppu = Box::new(Ppu2C02::new_ppu(MirroringMode::Horizontal));
    let mut chr = FlatChrRam::new_chr_ram();
    let mut sim = Mos6502Simulator::new(65_536);

    // Checked MMIO helpers
    bridge_ppu_write(&mut ppu, &mut chr, 0x2003, 0x00).unwrap();
    assert_eq!(bridge_ppu_read(&mut ppu, &mut chr, 0x2004), Ok(0xFF));

    // Populate CPU page $0200..$02FF for $4014 OAM DMA
    sim.mem.write_byte(0x0200, 0x44);
    sim.mem.write_byte(0x0201, 0x77);
    let stall = bridge_oam_dma_from_cpu(&mut ppu, &sim, 0x02, false).unwrap();
    assert_eq!(stall, 513);
    assert_eq!(ppu.ppu_read_oam(0), 0x44);
    assert_eq!(ppu.ppu_read_oam(1), 0x77);

    // Place NMI handler at $0400: LDA $2002; LDX #0x42; BRK
    sim.mem.write_byte(0xFFFA, 0x00);
    sim.mem.write_byte(0xFFFB, 0x04);
    let nmi_handler = [
        0xAD, 0x02, 0x20, // LDA $2002 (clears VBlank, reads bit 7 into A)
        0xA2, 0x42,       // LDX #$42
        BRK_OPCODE, // BRK (halt)
    ];
    sim.load_program_at(&nmi_handler, 0x0400).unwrap();

    // Direct NMI trigger test: verify PC/P pushed, I=1 set, PC=$0400
    sim.pc = 0x0300;
    sim.flag_i = false;
    let s_before = sim.s;
    let vec = bridge_trigger_nmi(&mut sim).unwrap();
    assert_eq!(vec, 0x0400);
    assert_eq!(sim.pc, 0x0400);
    assert!(sim.flag_i);
    assert_eq!(sim.s, s_before.wrapping_sub(3));
    assert_eq!(sim.mem.read_byte(0x0100 + s_before as usize), 0x03);
    assert_eq!(
        sim.mem
            .read_byte(0x0100 + s_before.wrapping_sub(1) as usize),
        0x00
    );

    // Full synchronized CPU + PPU program:
    // At $0300:
    //   LDA #$80; STA $2000  (enable NMI)
    //   LDA #$02; STA $4014  (trigger OAM DMA from page 2)
    // loop: JMP $030A         (spin until VBlank NMI fires and halts in handler!)
    // Advance PPU to scanline 240 dot 0 first so VBlank NMI triggers within ~200 instructions
    ppu.ppu_hard_reset();
    ppu.ppu_step_dots(240 * (DOTS_PER_SCANLINE as u32), &mut chr)
        .unwrap();
    let mut sim2 = Mos6502Simulator::new(65_536);
    sim2.mem.write_byte(0x0200, 0x55);
    sim2.mem.write_byte(0xFFFA, 0x00);
    sim2.mem.write_byte(0xFFFB, 0x04);
    sim2.load_program_at(&nmi_handler, 0x0400).unwrap();
    let main_prog = [
        0xA9, 0x80, // LDA #$80
        0x8D, 0x00, 0x20, // STA $2000
        0xA9, 0x02, // LDA #$02
        0x8D, 0x14, 0x40, // STA $4014
        0x4C, 0x0A, 0x03, // JMP $030A (infinite loop waiting for NMI)
    ];
    sim2.load_program_at(&main_prog, 0x0300).unwrap();
    sim2.flag_i = false;

    let mut cpu_cycles = 0u64;
    let executed =
        bridge_run_instructions(&mut ppu, &mut chr, &mut sim2, 500, &mut cpu_cycles).unwrap();
    assert!(executed < 500);
    assert!(sim2.halted);
    assert_eq!(sim2.x, 0x42);
    assert_eq!(sim2.a & 0x80, 0x80);
    assert_eq!(ppu.ppu_read_oam(0), 0x55);
}
