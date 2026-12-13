//! Hostile-input and deterministic 2,000-case fuzz suite for `sim-gameboy-ppu`.

#![forbid(unsafe_code)]

use sim_gameboy_ppu::{
    advance_scanline_ly, blit_dmg_shades_to_container, bridge_dispatch_interrupt,
    bridge_oam_dma_from_cpu, bridge_ppu_read, bridge_ppu_write, bridge_sync_ppu_to_cpu,
    compute_mode3_dots, validate_ppu_timing, validate_step_budget, window_triggers_on_line,
    BitDepth, DmgPalettePreset, GameBoyPpu, GameBoyPpuError, Palette, PixelContainer, PpuMode,
    Z80Simulator, DOTS_PER_SCANLINE, FRAME_PIXEL_COUNT, LCD_HEIGHT, LCD_WIDTH, MAX_STEP_CYCLES,
    OAM_SIZE, REG_IE, REG_IF, VRAM_SIZE,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_u16(&mut self) -> u16 {
        (self.next_u64() >> 48) as u16
    }

    fn next_u8(&mut self) -> u8 {
        (self.next_u64() >> 56) as u8
    }
}

#[test]
fn hostile_step_budgets_and_atomic_rollback() {
    let mut ppu = GameBoyPpu::new_ppu();
    ppu.ppu_mmio_write(0xFF42, 0x37).unwrap();
    ppu.ppu_mmio_write(0xFF43, 0x42).unwrap();
    ppu.ppu_step_cycles(123).unwrap();

    let before_ly = ppu.current_ly();
    let before_dot = ppu.current_dot();
    let before_mode = ppu.current_mode();
    let before_cycles = ppu.total_cycles_executed();
    let before_frames = ppu.total_frames_completed();

    for budget in [
        MAX_STEP_CYCLES + 1,
        u64::from(u32::MAX),
        usize::MAX as u64,
        u64::MAX,
    ] {
        assert!(matches!(
            ppu.ppu_step_cycles(budget),
            Err(GameBoyPpuError::StepBudgetExceeded { .. })
        ));
        assert_eq!(ppu.current_ly(), before_ly);
        assert_eq!(ppu.current_dot(), before_dot);
        assert_eq!(ppu.current_mode(), before_mode);
        assert_eq!(ppu.total_cycles_executed(), before_cycles);
        assert_eq!(ppu.total_frames_completed(), before_frames);
        assert_eq!(ppu.ppu_mmio_read(0xFF42).unwrap(), 0x37);
        assert_eq!(ppu.ppu_mmio_read(0xFF43).unwrap(), 0x42);
    }
}

#[test]
fn hostile_oob_buffers_and_atomic_dma_and_blit() {
    let mut ppu = GameBoyPpu::new_ppu();
    ppu.ppu_write_oam_direct(0, 0x5A).unwrap();
    ppu.ppu_write_vram_direct(0, 0xA5).unwrap();

    // Undersized OAM DMA must leave OAM and DMA register unchanged
    let short_dma = [0x99u8; OAM_SIZE - 1];
    assert!(matches!(
        ppu.ppu_oam_dma(0xC1, &short_dma),
        Err(GameBoyPpuError::BufferTooSmall { .. })
    ));
    assert_eq!(ppu.ppu_read_oam_direct(0).unwrap(), 0x5A);
    assert_eq!(ppu.ppu_mmio_read(0xFF46).unwrap(), 0x00);

    // OOB VRAM slice load must leave VRAM untouched
    let payload = [0x77u8; 16];
    assert!(matches!(
        ppu.ppu_load_vram_slice((VRAM_SIZE - 8) as u16, &payload),
        Err(GameBoyPpuError::AddressOutOfBounds { .. })
    ));
    assert_eq!(ppu.ppu_read_vram_direct((VRAM_SIZE - 8) as u16).unwrap(), 0);
    assert_eq!(ppu.ppu_read_vram_direct(0).unwrap(), 0xA5);

    // OOB direct & bus addresses
    assert!(ppu.ppu_read_vram_direct(VRAM_SIZE as u16).is_err());
    assert!(ppu.ppu_write_oam_direct(OAM_SIZE as u16, 1).is_err());
    assert!(ppu.ppu_mmio_read(0xFF3F).is_err());
    assert!(ppu.ppu_mmio_write(0xFF4C, 0).is_err());
    assert!(ppu.ppu_cpu_read(0x0000).is_err());
    assert!(ppu.ppu_cpu_write(0xFFFF, 0).is_err());
    assert!(ppu.shade_at(LCD_WIDTH, 0).is_err());
    assert!(ppu.shade_at(0, LCD_HEIGHT).is_err());

    // Wrong PixelContainer dimensions must leave dst untouched
    let mut bad_dim = PixelContainer::new(16, 16);
    bad_dim.data.fill(0x33);
    let snap = bad_dim.data.clone();
    assert!(matches!(
        ppu.ppu_blit_to_container(DmgPalettePreset::DmgGreen, &mut bad_dim),
        Err(GameBoyPpuError::ContainerDimensionsMismatch { .. })
    ));
    assert_eq!(bad_dim.data, snap);

    // Corrupt PixelContainer buffer length must fail atomically
    let mut bad_len = PixelContainer::new(u32::from(LCD_WIDTH), u32::from(LCD_HEIGHT));
    bad_len.data.pop();
    let snap_len = bad_len.data.clone();
    assert!(matches!(
        ppu.ppu_blit_to_container(DmgPalettePreset::DmgGrey, &mut bad_len),
        Err(GameBoyPpuError::BufferTooSmall { .. })
    ));
    assert_eq!(bad_len.data, snap_len);

    // Wrong palette depth and invalid shade > 3 must fail atomically
    let mut ok_dst = PixelContainer::new(u32::from(LCD_WIDTH), u32::from(LCD_HEIGHT));
    ok_dst.data.fill(0x44);
    let ok_snap = ok_dst.data.clone();
    let bpp8 = Palette::blank(BitDepth::Bpp8);
    assert!(matches!(
        ppu.ppu_blit_with_palette(&bpp8, &mut ok_dst),
        Err(GameBoyPpuError::InvalidPalette)
    ));
    assert_eq!(ok_dst.data, ok_snap);

    let bpp2 = DmgPalettePreset::DmgGreen.build_palette().unwrap();
    let mut bad_shades = vec![0u8; FRAME_PIXEL_COUNT];
    bad_shades[FRAME_PIXEL_COUNT - 1] = 4;
    assert!(matches!(
        blit_dmg_shades_to_container(&bad_shades, &bpp2, &mut ok_dst),
        Err(GameBoyPpuError::InvalidPaletteShade { shade: 4 })
    ));
    assert_eq!(ok_dst.data, ok_snap);
}

#[test]
fn hostile_lcd_off_window_edge_stat_blocking_and_sprite_overflow() {
    let mut ppu = GameBoyPpu::new_ppu();

    // Turn LCD off while stepping huge valid budget -> must stay at LY=0, dot=0, Mode 0
    ppu.ppu_mmio_write(0xFF40, 0x00).unwrap();
    let off_out = ppu.ppu_step_cycles(200_000).unwrap();
    assert!(!off_out.vblank_triggered);
    assert!(!off_out.stat_triggered);
    assert_eq!(ppu.current_ly(), 0);
    assert_eq!(ppu.current_dot(), 0);
    assert_eq!(ppu.current_mode(), PpuMode::HBlank);

    // Re-enable LCD with 40 sprites all on LY=0 (all Y=16, X=8)
    for i in 0..40 {
        ppu.ppu_write_oam_direct((i * 4) as u16, 16).unwrap();
        ppu.ppu_write_oam_direct((i * 4 + 1) as u16, 8).unwrap();
    }
    ppu.ppu_mmio_write(0xFF40, 0x93).unwrap();
    assert_eq!(ppu.current_scanline_sprite_count(), 10);
    assert!(ppu.scanline_oam_overflow());
    assert_eq!(ppu.current_mode3_duration(), 172 + 10 * 6);

    // Window edge: enable mid-frame at WY=20, WX=166 -> counter increments only on LY >= 20
    ppu.ppu_mmio_write(0xFF4A, 20).unwrap();
    ppu.ppu_mmio_write(0xFF4B, 166).unwrap();
    ppu.ppu_mmio_write(0xFF40, 0xB3).unwrap(); // LCD + Win + BG + OBJ
    ppu.ppu_step_cycles(25 * u64::from(DOTS_PER_SCANLINE))
        .unwrap();
    assert_eq!(ppu.current_window_line_counter(), 5);
}

#[test]
fn hostile_fuzz_2000_seeded_cases() {
    let mut rng = SplitMix64(0x6A09_E667_F3BC_C908);
    let mut ppu = GameBoyPpu::new_ppu();
    let mut cpu = Z80Simulator::new(65536);
    let mut dst = PixelContainer::new(u32::from(LCD_WIDTH), u32::from(LCD_HEIGHT));

    for case in 0..2_000usize {
        match case % 7 {
            0 => {
                let addr = 0xFF3E + (rng.next_u16() % 18);
                let val = rng.next_u8();
                let _ = ppu.ppu_mmio_write(addr, val);
                let _ = ppu.ppu_mmio_read(addr);
            }
            1 => {
                let addr = rng.next_u16();
                let val = rng.next_u8();
                let _ = ppu.ppu_cpu_write(addr, val);
                let _ = ppu.ppu_cpu_read(addr);
            }
            2 => {
                let cycles = match rng.next_u8() % 5 {
                    0 => 0,
                    1 => 1,
                    2 => 456,
                    3 => MAX_STEP_CYCLES + u64::from(rng.next_u16()),
                    _ => u64::from(rng.next_u16() % 2000),
                };
                let prev_ly = ppu.current_ly();
                let res = ppu.ppu_step_cycles(cycles);
                if cycles > MAX_STEP_CYCLES {
                    assert!(res.is_err());
                    assert_eq!(ppu.current_ly(), prev_ly);
                } else {
                    assert!(res.is_ok());
                    assert!(ppu.current_ly() < 154);
                    assert!(ppu.current_dot() < 456);
                }
            }
            3 => {
                let page = rng.next_u8();
                let _ = bridge_oam_dma_from_cpu(&mut ppu, &mut cpu, page);
                let addr = rng.next_u16();
                let val = rng.next_u8();
                let _ = bridge_ppu_write(&mut ppu, &mut cpu, addr, val);
                let _ = bridge_ppu_read(&ppu, &cpu, addr);
            }
            4 => {
                cpu.iff1 = (rng.next_u8() & 1) != 0;
                cpu.mem.write_byte(usize::from(REG_IE), rng.next_u8());
                cpu.mem.write_byte(usize::from(REG_IF), rng.next_u8());
                bridge_sync_ppu_to_cpu(&mut ppu, &mut cpu);
                let _ = bridge_dispatch_interrupt(&mut cpu);
            }
            5 => {
                let ly = rng.next_u8();
                let dot = rng.next_u16() % 600;
                let mode = rng.next_u8() % 6;
                let _ = validate_ppu_timing(ly, dot, mode);
                let _ = validate_step_budget(u64::from(rng.next_u16()) * 100);
                let _ = compute_mode3_dots(
                    rng.next_u8() % 12,
                    rng.next_u8() % 15,
                    (rng.next_u8() & 1) != 0,
                );
                let _ = advance_scanline_ly(ly);
                let _ = window_triggers_on_line(
                    (rng.next_u8() & 1) != 0,
                    (rng.next_u8() & 1) != 0,
                    ly,
                    rng.next_u8(),
                    rng.next_u8(),
                );
            }
            _ => {
                let preset = if (rng.next_u8() & 1) == 0 {
                    DmgPalettePreset::DmgGreen
                } else {
                    DmgPalettePreset::DmgGrey
                };
                assert!(ppu.ppu_blit_to_container(preset, &mut dst).is_ok());
            }
        }
    }
}
