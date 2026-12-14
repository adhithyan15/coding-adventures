//! Hardware conformance and integration test suite for `sim-gba-ppu-dma` (`GAME29a`).

#![forbid(unsafe_code)]

use std::mem::size_of;

use arm7tdmi_simulator::{Arm7TdmiSimulator, InstructionSet, Mode, CPSR_I, CPSR_T};
use sim_gba_ppu_dma::registers::*;
use sim_gba_ppu_dma::{
    rgb555_to_rgba8, rgba8_to_rgb555, validate_dma_word_count, validate_framebuffer_bytes,
    validate_mmio_alignment, validate_scanline_dot, validate_step_cycles, validate_video_mode,
    BlendMode, DmaController, DmaStartTiming, GbaError, GbaHardware, GbaMemoryBus, GbaPpu,
    PixelContainer, PureCapabilities, CYCLES_PER_FRAME, CYCLES_PER_SCANLINE, DMA_MAX_WORDS_012,
    DMA_MAX_WORDS_3, FRAME_RGBA_BYTES, HBLANK_CYCLES, HDRAW_CYCLES, IRQ_DMA1, IRQ_HBLANK,
    IRQ_VBLANK, IRQ_VCOUNT, LCD_HEIGHT, LCD_WIDTH, MAX_STEP_CYCLES, OAM_BASE, PRAM_BASE, REG_IE,
    REG_IF, REG_IME, TOTAL_SCANLINES, VISIBLE_SCANLINES, VRAM_BASE,
};

struct FlatBus {
    ram: Vec<u8>,
    ppu: GbaPpu,
}

impl FlatBus {
    fn new() -> Self {
        Self {
            ram: vec![0_u8; 64 * 1024],
            ppu: GbaPpu::new_ppu(),
        }
    }
}

impl GbaMemoryBus for FlatBus {
    fn read_u16(&mut self, addr: u32) -> Result<u16, GbaError> {
        if addr < self.ram.len() as u32 {
            let idx = addr as usize;
            if idx + 1 >= self.ram.len() {
                return Err(GbaError::BusFault { address: addr });
            }
            return Ok(u16::from_le_bytes([self.ram[idx], self.ram[idx + 1]]));
        }
        if (PRAM_BASE..PRAM_BASE + 1024).contains(&addr) {
            return self.ppu.read_pram_u16((addr - PRAM_BASE) as usize);
        }
        if (VRAM_BASE..VRAM_BASE + 96 * 1024).contains(&addr) {
            return self.ppu.read_vram_u16((addr - VRAM_BASE) as usize);
        }
        if (OAM_BASE..OAM_BASE + 1024).contains(&addr) {
            return self.ppu.read_oam_u16((addr - OAM_BASE) as usize);
        }
        Err(GbaError::BusFault { address: addr })
    }

    fn write_u16(&mut self, addr: u32, value: u16) -> Result<(), GbaError> {
        if addr < self.ram.len() as u32 {
            let idx = addr as usize;
            if idx + 1 >= self.ram.len() {
                return Err(GbaError::BusFault { address: addr });
            }
            let bytes = value.to_le_bytes();
            self.ram[idx] = bytes[0];
            self.ram[idx + 1] = bytes[1];
            return Ok(());
        }
        if (PRAM_BASE..PRAM_BASE + 1024).contains(&addr) {
            return self.ppu.write_pram_u16((addr - PRAM_BASE) as usize, value);
        }
        if (VRAM_BASE..VRAM_BASE + 96 * 1024).contains(&addr) {
            return self.ppu.write_vram_u16((addr - VRAM_BASE) as usize, value);
        }
        if (OAM_BASE..OAM_BASE + 1024).contains(&addr) {
            return self.ppu.write_oam_u16((addr - OAM_BASE) as usize, value);
        }
        Err(GbaError::BusFault { address: addr })
    }

    fn read_u32(&mut self, addr: u32) -> Result<u32, GbaError> {
        let lo = u32::from(self.read_u16(addr)?);
        let hi = u32::from(self.read_u16(addr + 2)?);
        Ok(lo | (hi << 16))
    }

    fn write_u32(&mut self, addr: u32, value: u32) -> Result<(), GbaError> {
        self.write_u16(addr, (value & 0xFFFF) as u16)?;
        self.write_u16(addr + 2, (value >> 16) as u16)
    }
}

#[test]
fn warrant_ops_and_stack_footprint() {
    let _cap = PureCapabilities;
    assert!(size_of::<GbaPpu>() <= 8192);
    assert!(size_of::<DmaController>() <= 8192);
    assert!(size_of::<GbaHardware>() <= 8192);

    assert_eq!(validate_step_cycles(1), Ok(true));
    assert_eq!(validate_step_cycles(CYCLES_PER_FRAME), Ok(true));
    assert_eq!(validate_step_cycles(MAX_STEP_CYCLES), Ok(true));
    assert_eq!(
        validate_step_cycles(0),
        Err(GbaError::InvalidStepCycles { cycles: 0 })
    );
    assert_eq!(
        validate_step_cycles(MAX_STEP_CYCLES + 1),
        Err(GbaError::InvalidStepCycles {
            cycles: MAX_STEP_CYCLES + 1
        })
    );

    assert_eq!(validate_mmio_alignment(0x0400_0000, 4), Ok(true));
    assert_eq!(validate_mmio_alignment(0x0400_0002, 2), Ok(true));
    assert_eq!(validate_mmio_alignment(0x0400_0001, 1), Ok(true));
    assert_eq!(
        validate_mmio_alignment(0x0400_0001, 2),
        Err(GbaError::UnalignedAccess {
            address: 0x0400_0001,
            width: 2
        })
    );
    assert_eq!(
        validate_mmio_alignment(0x0400_0002, 4),
        Err(GbaError::UnalignedAccess {
            address: 0x0400_0002,
            width: 4
        })
    );

    for m in 0..=5 {
        assert_eq!(validate_video_mode(m), Ok(true));
    }
    assert_eq!(
        validate_video_mode(6),
        Err(GbaError::InvalidVideoMode { mode: 6 })
    );

    assert_eq!(validate_scanline_dot(0, 0), Ok(true));
    assert_eq!(
        validate_scanline_dot(TOTAL_SCANLINES - 1, CYCLES_PER_SCANLINE as u16 - 1),
        Ok(true)
    );
    assert_eq!(
        validate_scanline_dot(TOTAL_SCANLINES, 0),
        Err(GbaError::InvalidScanline {
            vcount: TOTAL_SCANLINES
        })
    );
    assert_eq!(
        validate_scanline_dot(0, CYCLES_PER_SCANLINE as u16),
        Err(GbaError::InvalidDot {
            dot: CYCLES_PER_SCANLINE as u16
        })
    );

    assert_eq!(validate_dma_word_count(0, 0), Ok(DMA_MAX_WORDS_012));
    assert_eq!(validate_dma_word_count(2, 128), Ok(128));
    assert_eq!(validate_dma_word_count(3, 0), Ok(DMA_MAX_WORDS_3));
    assert_eq!(validate_framebuffer_bytes(FRAME_RGBA_BYTES), Ok(true));
    assert_eq!(
        validate_framebuffer_bytes(FRAME_RGBA_BYTES - 4),
        Err(GbaError::InvalidFramebufferSize {
            width: LCD_WIDTH as u32,
            height: LCD_HEIGHT as u32,
            byte_len: FRAME_RGBA_BYTES - 4,
        })
    );
}

#[test]
fn scanline_timing_dispstat_and_hard_reset() {
    let mut ppu = GbaPpu::new_ppu();
    // Enable VBlank, HBlank, VCount IRQs with LYC = 100.
    ppu.write_mmio_u16(REG_DISPSTAT, (100 << 8) | (1 << 5) | (1 << 4) | (1 << 3))
        .unwrap();
    assert_eq!(ppu.vcount(), 0);
    assert_eq!(ppu.dot(), 0);
    assert!(!ppu.in_hblank());
    assert!(!ppu.in_vblank_scanline());

    // Step into HBlank on line 0.
    let r1 = ppu.step_cycles(u32::from(HDRAW_CYCLES)).unwrap();
    assert_eq!(ppu.vcount(), 0);
    assert_eq!(ppu.dot(), HDRAW_CYCLES);
    assert!(ppu.in_hblank());
    assert_eq!(r1.hblank_events, 1);
    assert_ne!(r1.irq_flags & IRQ_HBLANK, 0);
    assert!(r1.trigger_hblank_dma);
    assert_ne!(ppu.read_mmio_u16(REG_DISPSTAT).unwrap() & (1 << 1), 0);

    // Finish line 0 (272 cycles) + 99 more lines -> reach VCOUNT = 100.
    let r2 = ppu
        .step_cycles(u32::from(HBLANK_CYCLES) + 99 * CYCLES_PER_SCANLINE)
        .unwrap();
    assert_eq!(ppu.vcount(), 100);
    assert_eq!(ppu.dot(), 0);
    assert_ne!(r2.irq_flags & IRQ_VCOUNT, 0);
    assert_ne!(ppu.read_mmio_u16(REG_DISPSTAT).unwrap() & (1 << 2), 0);

    // Step to VBlank (line 160).
    let r3 = ppu.step_cycles(60 * CYCLES_PER_SCANLINE).unwrap();
    assert_eq!(ppu.vcount(), VISIBLE_SCANLINES);
    assert!(ppu.in_vblank_scanline());
    assert_eq!(r3.vblank_events, 1);
    assert!(r3.trigger_vblank_dma);
    assert_ne!(r3.irq_flags & IRQ_VBLANK, 0);
    assert_ne!(ppu.read_mmio_u16(REG_DISPSTAT).unwrap() & (1 << 0), 0);

    // Finish frame (68 remaining scanlines -> VCOUNT wraps to 0, frame_count == 1).
    let r4 = ppu.step_cycles(68 * CYCLES_PER_SCANLINE).unwrap();
    assert_eq!(ppu.vcount(), 0);
    assert_eq!(r4.frames_completed, 1);
    assert_eq!(ppu.frame_count, 1);
    assert!(!ppu.in_vblank_scanline());

    // Hard reset zeroes everything cleanly.
    ppu.write_pram_u16(0, 0x1234).unwrap();
    ppu.write_vram_u16(0, 0x5678).unwrap();
    ppu.write_oam_u16(0, 0x0040).unwrap();
    ppu.gba_hard_reset();
    assert_eq!(ppu.vcount(), 0);
    assert_eq!(ppu.dot(), 0);
    assert_eq!(ppu.frame_count, 0);
    assert_eq!(ppu.read_pram_u16(0).unwrap(), 0);
    assert_eq!(ppu.read_vram_u16(0).unwrap(), 0);
    assert_eq!(ppu.read_oam_u16(0).unwrap(), 0);
}

#[test]
fn mode3_mode4_mode5_rendering_and_pixel_container_blit() {
    let mut ppu = GbaPpu::new_ppu();
    let mut container = PixelContainer::new(LCD_WIDTH as u32, LCD_HEIGHT as u32);

    // Mode 3: 240x160 RGB555 bitmap.
    let red555 = rgba8_to_rgb555(255, 0, 0);
    let blue555 = rgba8_to_rgb555(0, 0, 255);
    ppu.write_mmio_u16(REG_DISPCNT, 3 | (1 << 10)).unwrap();
    ppu.write_vram_u16(0, red555).unwrap();
    ppu.write_vram_u16((10 * LCD_WIDTH + 20) * 2, blue555)
        .unwrap();
    ppu.step_cycles(CYCLES_PER_FRAME).unwrap();
    ppu.blit_to_pixel_container(&mut container).unwrap();
    assert_eq!(container.pixel_at(0, 0), (255, 0, 0, 255));
    assert_eq!(container.pixel_at(20, 10), (0, 0, 255, 255));

    // Mode 4: double-buffered 8-bit paletted (page 0 vs page 1).
    ppu.gba_hard_reset();
    let green555 = rgba8_to_rgb555(0, 255, 0);
    let cyan555 = rgba8_to_rgb555(0, 255, 255);
    ppu.write_pram_u16(2, green555).unwrap();
    ppu.write_pram_u16(4, cyan555).unwrap();
    ppu.vram_mut()[5] = 1; // page 0 pixel (5, 0)
    ppu.vram_mut()[0xA000 + 5] = 2; // page 1 pixel (5, 0)

    // Page 0
    ppu.write_mmio_u16(REG_DISPCNT, 4 | (1 << 10)).unwrap();
    ppu.step_cycles(CYCLES_PER_FRAME).unwrap();
    ppu.blit_to_pixel_container(&mut container).unwrap();
    assert_eq!(container.pixel_at(5, 0), (0, 255, 0, 255));

    // Page 1 (DISPCNT bit 4)
    ppu.write_mmio_u16(REG_DISPCNT, 4 | (1 << 4) | (1 << 10))
        .unwrap();
    ppu.step_cycles(CYCLES_PER_FRAME).unwrap();
    ppu.blit_to_pixel_container(&mut container).unwrap();
    assert_eq!(container.pixel_at(5, 0), (0, 255, 255, 255));

    // Mode 5: 160x128 RGB555 double-buffered + backdrop outside 160x128.
    ppu.gba_hard_reset();
    let backdrop = rgba8_to_rgb555(16, 32, 48);
    let white555 = rgba8_to_rgb555(255, 255, 255);
    ppu.write_pram_u16(0, backdrop).unwrap();
    ppu.write_vram_u16(0xA000 + (127 * 160 + 159) * 2, white555)
        .unwrap();
    ppu.write_mmio_u16(REG_DISPCNT, 5 | (1 << 4) | (1 << 10))
        .unwrap();
    ppu.step_cycles(CYCLES_PER_FRAME).unwrap();
    ppu.blit_to_pixel_container(&mut container).unwrap();
    assert_eq!(container.pixel_at(159, 127), (255, 255, 255, 255));
    let expected_bd = rgb555_to_rgba8(backdrop);
    assert_eq!(
        container.pixel_at(160, 128),
        (
            expected_bd[0],
            expected_bd[1],
            expected_bd[2],
            expected_bd[3]
        )
    );
}

#[test]
fn mode0_text_mode2_affine_oam_window_and_blending() {
    let mut ppu = GbaPpu::new_ppu();

    // Mode 0: BG0 4bpp text tile (char base 0, screen base 1 => 0x0800), plus 8x8 OBJ sprite.
    ppu.write_mmio_u16(REG_DISPCNT, (1 << 8) | (1 << 12) | (1 << 13))
        .unwrap();
    // Disable unused OAM entries 1..128 (attr0 bit 9 = 1 when bit 8 = 0).
    for slot in 1..128 {
        ppu.write_oam_u16(slot * 8, 1 << 9).unwrap();
    }
    ppu.write_mmio_u16(REG_BG0CNT, (1 << 8) | 1).unwrap(); // priority 1, screen base 1
    ppu.write_pram_u16(0, 0x0000).unwrap(); // backdrop black
    ppu.write_pram_u16(2, 0x001F).unwrap(); // BG palette 0 index 1 = red
    ppu.write_pram_u16(512 + 2, 0x7C00).unwrap(); // OBJ palette 0 index 1 = blue

    // Tile 1 at char base 0 (offset 32..64): solid index 1.
    for b in 32..64 {
        ppu.vram_mut()[b] = 0x11;
    }
    // Map entries (0, 0) and (1, 0) at screen base 1 (0x0800..0x0804) = tile 1.
    ppu.write_vram_u16(0x0800, 1).unwrap();
    ppu.write_vram_u16(0x0802, 1).unwrap();

    // OBJ Tile 0 at 0x10000: solid index 1.
    for b in 0..32 {
        ppu.vram_mut()[0x1_0000 + b] = 0x11;
    }
    // OAM slot 0: at (x=0, y=0), 8x8, 4bpp, priority 1 (ties with BG0 -> OBJ wins!), semi-transparent.
    ppu.write_oam_u16(0, 1 << 10).unwrap(); // attr0: y=0, mode=1 (semi-transparent)
    ppu.write_oam_u16(2, 0).unwrap(); // attr1: x=0
    ppu.write_oam_u16(4, 1 << 10).unwrap(); // attr2: tile=0, prio=1

    // Window 0 covers x=[0, 16), y=[0, 16) with BG0 + OBJ + ColorEffect enabled;
    // outside Window 0 only backdrop shows.
    ppu.write_mmio_u16(REG_WIN0H, 16).unwrap();
    ppu.write_mmio_u16(REG_WIN0V, 16).unwrap();
    ppu.write_mmio_u16(REG_WININ, 0x003F).unwrap();
    ppu.write_mmio_u16(REG_WINOUT, 0x0000).unwrap();

    // BLDCNT: 2nd target = BG0 (bit 8); EVA=8, EVB=8 -> 50/50 blend of blue (0x7C00) & red (0x001F).
    ppu.write_mmio_u16(REG_BLDCNT, 1 << 8).unwrap();
    ppu.write_mmio_u16(REG_BLDALPHA, (8 << 8) | 8).unwrap();

    ppu.step_cycles(CYCLES_PER_FRAME).unwrap();
    // At (0, 0): semi-transparent blue OBJ blended 50/50 with red BG0 => r=15, b=15 (0x3C0F).
    let px0 = ppu.framebuffer_rgb555()[0];
    assert_eq!(px0 & 0x1F, 15);
    assert_eq!((px0 >> 10) & 0x1F, 15);
    // At (10, 0): outside sprite, inside WIN0 -> pure BG0 red (0x001F).
    assert_eq!(ppu.framebuffer_rgb555()[10], 0x001F);
    // At (20, 0): outside WIN0 -> backdrop black (0x0000).
    assert_eq!(ppu.framebuffer_rgb555()[20], 0x0000);

    // Mode 2 affine BG2 with 2x scale (PA=128, PD=128 -> half step per pixel) + wraparound.
    ppu.gba_hard_reset();
    ppu.write_mmio_u16(REG_DISPCNT, 2 | (1 << 10)).unwrap();
    ppu.write_mmio_u16(REG_BG2CNT, (1 << 13) | (1 << 8))
        .unwrap(); // screen base 1, wraparound
    ppu.write_mmio_u16(REG_BG2PA, 128).unwrap();
    ppu.write_mmio_u16(REG_BG2PD, 128).unwrap();
    ppu.write_pram_u16(2, 0x03E0).unwrap(); // green
    ppu.vram_mut()[0x0800] = 1; // tile 1 at map (0, 0)
    for b in 64..128 {
        ppu.vram_mut()[b] = 1; // 8bpp tile 1
    }
    ppu.step_cycles(CYCLES_PER_FRAME).unwrap();
    // 8px tile scaled 2x covers x = 0..16.
    assert_eq!(ppu.framebuffer_rgb555()[0], 0x03E0);
    assert_eq!(ppu.framebuffer_rgb555()[15], 0x03E0);
    assert_eq!(ppu.framebuffer_rgb555()[16], 0x0000);

    // Export palette & paint-palette-blend helper sanity check.
    let pal = ppu.export_bg_palette(Some(0)).unwrap();
    assert_eq!(pal.entry_count(), 16);
    let blended = GbaPpu::blend_rgb555_with_mode(BlendMode::Alpha, 0x001F, 0x7C00, 128);
    assert!((blended & 0x1F) >= 14);
}

#[test]
fn dma_channels_priority_caps_and_sound_fifo_hook() {
    let mut dma = DmaController::new();
    let mut bus = FlatBus::new();

    // Populate source pattern in RAM at 0x0100.
    for i in 0..8_u32 {
        bus.write_u32(0x0100 + i * 4, 0x1111_0000 + i).unwrap();
    }

    // Channel 1 Immediate 32-bit copy of 4 words from 0x0100 -> PRAM (0x0500_0000) with IRQ.
    dma.write_u32(0x0400_00BC, 0x0100).unwrap();
    dma.write_u32(0x0400_00C0, PRAM_BASE).unwrap();
    dma.write_u16(0x0400_00C4, 4).unwrap();
    dma.write_u16(0x0400_00C6, (1 << 15) | (1 << 14) | (1 << 10))
        .unwrap();
    let sum = dma.run_pending_immediate(&mut bus).unwrap();
    assert_eq!(sum.channels_run, 1 << 1);
    assert_eq!(sum.units_transferred, 4);
    assert_eq!(sum.bytes_transferred, 16);
    assert_eq!(sum.irq_flags, IRQ_DMA1);
    assert_eq!(bus.ppu.read_pram_u32(0).unwrap(), 0x1111_0000);
    assert_eq!(bus.ppu.read_pram_u32(12).unwrap(), 0x1111_0003);

    // GAME29b Sound FIFO DMA hook on channel 1 (Special timing, repeat, fixed DAD, 4 words).
    dma.write_u32(0x0400_00BC, 0x0100).unwrap();
    dma.write_u32(0x0400_00C0, 0x0200).unwrap();
    dma.write_u16(0x0400_00C4, 0).unwrap();
    dma.write_u16(0x0400_00C6, (1 << 15) | (3 << 12) | (1 << 10) | (1 << 9))
        .unwrap();
    let fifo_sum = dma.trigger_sound_fifo_dma(1, &mut bus).unwrap();
    assert_eq!(fifo_sum.units_transferred, 4);
    assert_eq!(fifo_sum.bytes_transferred, 16);
    // DAD stayed fixed, so last word at 0x0200 is the 4th word (0x1111_0003).
    assert_eq!(bus.read_u32(0x0200).unwrap(), 0x1111_0003);
    // Channel remains enabled because Repeat is set on Special timing.
    assert!(dma.channels[1].enabled());

    // VBlank DMA trigger on channel 3 with CNT_L = 0 -> 65_536 halfwords? Test smaller 16 halfwords
    // and verify DMA0..2/DMA3 word count resolution separately.
    dma.reset();
    dma.write_u32(0x0400_00D4, 0x0100).unwrap();
    dma.write_u32(0x0400_00D8, VRAM_BASE).unwrap();
    dma.write_u16(0x0400_00DC, 8).unwrap();
    dma.write_u16(0x0400_00DE, (1 << 15) | (1 << 12)).unwrap(); // VBlank, 16-bit
    let vb_sum = dma
        .trigger_timing(DmaStartTiming::VBlank, &mut bus)
        .unwrap();
    assert_eq!(vb_sum.channels_run, 1 << 3);
    assert_eq!(vb_sum.bytes_transferred, 16);
    assert_eq!(bus.ppu.read_vram_u32(0).unwrap(), 0x1111_0000);
}

#[test]
fn arm7_bridge_mmio_dma_and_irq_vectoring() {
    let mut hw = GbaHardware::new();
    let mut cpu = Arm7TdmiSimulator::new();

    // Load a tiny ARM program at 0x0100: MOV R0, #42 (0xE3A0002A) + B . (0xEAFFFFFE)
    let prog = [
        0x2A, 0x00, 0xA0, 0xE3, // MOV R0, #42
        0xFE, 0xFF, 0xFF, 0xEA, // B .
    ];
    cpu.load(&prog, 0x0100, InstructionSet::Arm).unwrap();

    // Clear CPSR.I so CPU accepts IRQs.
    let mut st = cpu.get_state();
    st.cpsr &= !(CPSR_I | CPSR_T);
    cpu.restore(st).unwrap();

    // Configure IE/IME and DISPSTAT VBlank IRQ via bridge MMIO writes.
    hw.bridge_write_u16(&mut cpu, REG_IE, IRQ_VBLANK).unwrap();
    hw.bridge_write_u16(&mut cpu, REG_IME, 1).unwrap();
    hw.bridge_write_u16(&mut cpu, REG_DISPSTAT, 1 << 3).unwrap();

    // Step one ARM instruction + 160 scanlines to trigger VBlank IRQ.
    let s1 = hw
        .bridge_step_cpu_and_devices(&mut cpu, 160 * CYCLES_PER_SCANLINE)
        .unwrap();
    assert_eq!(cpu.read_register(0).unwrap(), 42);
    assert_ne!(hw.irqs.if_reg & IRQ_VBLANK, 0);
    assert!(s1.irq_pending_for_cpu);

    // Next step vectors CPU to 0x0000_0018 in Mode::Irq with CPSR_I set.
    assert!(hw.bridge_vector_irq_if_pending(&mut cpu).unwrap());
    assert_eq!(cpu.state().registers.pc, 0x0000_0018);
    assert_eq!(cpu.state().cpsr & 0x1F, Mode::Irq as u32);
    assert_ne!(cpu.state().cpsr & CPSR_I, 0);

    // Write-1-to-clear IF acknowledges the VBlank IRQ.
    hw.bridge_write_u16(&mut cpu, REG_IF, IRQ_VBLANK).unwrap();
    assert_eq!(hw.bridge_read_u16(&cpu, REG_IF).unwrap() & IRQ_VBLANK, 0);
}

#[test]
fn mode1_affine_oam_objwin_and_brightness_fade() {
    let mut ppu = GbaPpu::new_ppu();

    // Disable all 128 OAM slots initially.
    for slot in 0..128 {
        ppu.write_oam_u16(slot * 8, 1 << 9).unwrap();
    }

    // Mode 1: BG0 text + OBJ + OBJWIN + WIN1, 1D OBJ mapping.
    ppu.write_mmio_u16(
        REG_DISPCNT,
        1 | (1 << 6) | (1 << 8) | (1 << 12) | (1 << 14) | (1 << 15),
    )
    .unwrap();
    ppu.write_mmio_u16(REG_BG0CNT, 1 << 8).unwrap(); // char base 0, screen base 1
    ppu.write_pram_u16(0, 0x0000).unwrap(); // backdrop black
    ppu.write_pram_u16(2, 0x0010).unwrap(); // BG palette index 1 = medium red (16)
    ppu.write_pram_u16(512 + 2, 0x03E0).unwrap(); // OBJ palette index 1 = bright green

    // BG0 tile 1 filled with index 1 across screen row 0.
    for b in 32..64 {
        ppu.vram_mut()[b] = 0x11;
    }
    for tx in 0..32 {
        ppu.write_vram_u16(0x0800 + tx * 2, 1).unwrap();
    }

    // OBJ tile 1 (1D) at 0x10020 filled with index 1.
    for b in 0..32 {
        ppu.vram_mut()[0x1_0020 + b] = 0x11;
    }

    // OAM slot 0: Affine sprite (8x8, double-size 16x16 box, identity matrix 0) at (x=0, y=0).
    ppu.write_oam_u16(0, (1 << 8) | (1 << 9)).unwrap(); // affine + double-size
    ppu.write_oam_u16(2, 0).unwrap(); // x=0, affine matrix 0
    ppu.write_oam_u16(4, 1).unwrap(); // tile=1
    ppu.write_oam_u16(6, 256).unwrap(); // PA = 1.0
    ppu.write_oam_u16(14, 0).unwrap(); // PB = 0.0
    ppu.write_oam_u16(22, 0).unwrap(); // PC = 0.0
    ppu.write_oam_u16(30, 256).unwrap(); // PD = 1.0

    // OAM slot 1: OBJ Window mask sprite (8x8) at (x=24, y=0), obj_mode=2.
    ppu.write_oam_u16(8, 2 << 10).unwrap();
    ppu.write_oam_u16(10, 24).unwrap();
    ppu.write_oam_u16(12, 1).unwrap();

    // WIN1 wraps horizontally: x >= 230 or x < 20? Set WIN1H=(16 << 8) | 20 => [16, 20), WIN1V=0..8.
    ppu.write_mmio_u16(REG_WIN1H, (16 << 8) | 20).unwrap();
    ppu.write_mmio_u16(REG_WIN1V, 8).unwrap();
    // WIN1 allows BG0 + ColorEffect; OBJWIN allows BG0 only (no ColorEffect); OUTSIDE allows nothing.
    ppu.write_mmio_u16(REG_WININ, 0x21 << 8).unwrap();
    ppu.write_mmio_u16(REG_WINOUT, 0x01 << 8).unwrap();

    // BrightnessIncrease on BG0 with EVY = 8 (+50% toward (31, 31, 31): (16,0,0) -> (23, 15, 15)).
    ppu.write_mmio_u16(REG_BLDCNT, (1 << 0) | (2 << 6)).unwrap();
    ppu.write_mmio_u16(REG_BLDY, 8).unwrap();

    ppu.step_cycles(CYCLES_PER_FRAME).unwrap();
    // Inside WIN1 (x=18): BG0 brightened red (23 | (15 << 5) | (15 << 10) = 15863).
    assert_eq!(ppu.framebuffer_rgb555()[18], 23 | (15 << 5) | (15 << 10));
    // Inside OBJWIN (x=26): BG0 unbrightened red (16).
    assert_eq!(ppu.framebuffer_rgb555()[26], 16);
    // Outside all windows (x=40): backdrop black (0).
    assert_eq!(ppu.framebuffer_rgb555()[40], 0);
}
