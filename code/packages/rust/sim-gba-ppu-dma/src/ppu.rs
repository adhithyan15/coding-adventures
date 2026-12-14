//! GBA Picture Processing Unit (`GbaPpu`): Modes 0–5, 128 OAM sprites + 32 affine matrices,
//! hardware windowing, alpha blending / brightness fade, and exact scanline timing.
//!
//! Large hardware memories (96 KiB VRAM, 1 KiB PRAM, 1 KiB OAM, 240x160 RGB555 framebuffer,
//! and scanline compositing scratch buffers) are heap-allocated once in [`GbaPpu::new_ppu`]
//! so `size_of::<GbaPpu>()` stays well under 8 KiB (`<= 8 KiB` stack budget) and
//! [`GbaPpu::gba_hard_reset`] clears all state in place with **zero heap allocations**.

use paint_palette_blend::{blend_pixel, BlendMode};
use palette_indexed::{BitDepth, Palette, Rgba8};
use pixel_container::PixelContainer;
use sprite_oam::{AffineParams, SpriteShape, SpriteSize};

use crate::registers::{BgControl, PpuRegisters};
use crate::types::{
    check_alignment, read_le_u16, read_le_u32, rgb555_to_rgba8, write_le_u16, write_le_u32,
    BlendEffect, GbaError, VideoModeKind, CYCLES_PER_SCANLINE, FRAME_PIXELS, FRAME_RGBA_BYTES,
    HDRAW_CYCLES, IRQ_HBLANK, IRQ_VBLANK, IRQ_VCOUNT, LCD_HEIGHT, LCD_WIDTH, MAX_STEP_CYCLES,
    OAM_AFFINE_COUNT, OAM_SIZE, OAM_SPRITE_COUNT, PRAM_SIZE, TOTAL_SCANLINES, VISIBLE_SCANLINES,
    VRAM_SIZE,
};

const OPAQUE_BIT: u16 = 0x8000;
const LAYER_OBJ: u8 = 4;
const LAYER_BD: u8 = 5;

/// Events emitted while stepping [`GbaPpu::step_cycles`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PpuStepResult {
    /// Total cycles advanced.
    pub cycles_stepped: u32,
    /// Number of visible frames completed (`VCOUNT` wrapped from `227` to `0`, or entered `160`).
    pub frames_completed: u32,
    /// Number of scanline HBlank transitions crossed.
    pub hblank_events: u32,
    /// Number of VBlank start transitions (`VCOUNT == 160`, dot `0`) crossed.
    pub vblank_events: u32,
    /// Interrupt flags (`IRQ_VBLANK`, `IRQ_HBLANK`, `IRQ_VCOUNT`) triggered when enabled in `DISPSTAT`.
    pub irq_flags: u16,
    /// `true` if a VBlank DMA trigger should fire.
    pub trigger_vblank_dma: bool,
    /// `true` if an HBlank DMA trigger should fire on a visible scanline.
    pub trigger_hblank_dma: bool,
}

/// Deterministic GBA PPU simulation state with boxed hardware memories.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GbaPpu {
    /// PPU MMIO register bank and affine reference latches.
    pub regs: PpuRegisters,
    /// Current dot within the current scanline (`0..1232`).
    pub dot: u16,
    /// Total frames rendered since reset.
    pub frame_count: u64,
    /// 96 KiB Video RAM (`0x0600_0000`–`0x0601_7FFF`), boxed once.
    vram: Box<[u8]>,
    /// 1 KiB Palette RAM (`0x0500_0000`–`0x0500_03FF`), boxed once.
    pram: Box<[u8]>,
    /// 1 KiB Object Attribute Memory (`0x0700_0000`–`0x0700_03FF`), boxed once.
    oam: Box<[u8]>,
    /// 240x160 RGB555 LCD framebuffer (`38_400` halfwords), boxed once.
    framebuffer: Box<[u16]>,
    /// Scratch buffer for BG0..BG3 scanline pixels (`4 * 240` halfwords), boxed once.
    bg_scratch: Box<[u16]>,
    /// Scratch buffer for OBJ scanline pixels (`240` halfwords), boxed once.
    obj_pixels: Box<[u16]>,
    /// Scratch buffer for OBJ scanline priorities (`240` bytes), boxed once.
    obj_prio: Box<[u8]>,
    /// Scratch buffer for OBJ semi-transparency flags (`240` bytes), boxed once.
    obj_semi: Box<[u8]>,
    /// Scratch buffer for OBJ window mask (`240` bytes), boxed once.
    obj_win: Box<[u8]>,
}

impl Default for GbaPpu {
    fn default() -> Self {
        Self::new_ppu()
    }
}

impl GbaPpu {
    /// Allocates a fresh [`GbaPpu`] with boxed PRAM (1 KiB), VRAM (96 KiB), OAM (1 KiB),
    /// RGB555 framebuffer (`240x160`), and scanline scratch buffers.
    ///
    /// Keeps `size_of::<GbaPpu>()` compact (`<= 8 KiB`) and avoids large stack temporaries.
    pub fn new_ppu() -> Self {
        let mut ppu = Self {
            regs: PpuRegisters::new(),
            dot: 0,
            frame_count: 0,
            vram: vec![0_u8; VRAM_SIZE].into_boxed_slice(),
            pram: vec![0_u8; PRAM_SIZE].into_boxed_slice(),
            oam: vec![0_u8; OAM_SIZE].into_boxed_slice(),
            framebuffer: vec![0_u16; FRAME_PIXELS].into_boxed_slice(),
            bg_scratch: vec![0_u16; LCD_WIDTH * 4].into_boxed_slice(),
            obj_pixels: vec![0_u16; LCD_WIDTH].into_boxed_slice(),
            obj_prio: vec![0_u8; LCD_WIDTH].into_boxed_slice(),
            obj_semi: vec![0_u8; LCD_WIDTH].into_boxed_slice(),
            obj_win: vec![0_u8; LCD_WIDTH].into_boxed_slice(),
        };
        ppu.sync_dispstat_flags();
        ppu
    }

    /// Resets all PPU registers, timing counters, and boxed VRAM/PRAM/OAM/framebuffer
    /// in place via `.fill(0)` with **zero heap allocations**.
    pub fn gba_hard_reset(&mut self) {
        self.regs.reset();
        self.dot = 0;
        self.frame_count = 0;
        self.vram.fill(0);
        self.pram.fill(0);
        self.oam.fill(0);
        self.framebuffer.fill(0);
        self.bg_scratch.fill(0);
        self.obj_pixels.fill(0);
        self.obj_prio.fill(0);
        self.obj_semi.fill(0);
        self.obj_win.fill(0);
        self.sync_dispstat_flags();
    }

    /// Returns the current scanline (`VCOUNT`, `0..=227`).
    #[inline]
    pub const fn vcount(&self) -> u16 {
        self.regs.vcount
    }

    /// Returns the current dot within the scanline (`0..=1231`).
    #[inline]
    pub const fn dot(&self) -> u16 {
        self.dot
    }

    /// Returns `true` if `VCOUNT` is in the VBlank period (`160..=227`).
    #[inline]
    pub const fn in_vblank_scanline(&self) -> bool {
        self.regs.vcount >= VISIBLE_SCANLINES
    }

    /// Returns `true` if the current dot is in HBlank (`dot >= 960`).
    #[inline]
    pub const fn in_hblank(&self) -> bool {
        self.dot >= HDRAW_CYCLES
    }

    /// Returns the active [`VideoModeKind`] or `Err(GbaError::InvalidVideoMode)` for modes 6–7.
    pub const fn video_mode(&self) -> Result<VideoModeKind, GbaError> {
        VideoModeKind::from_bits(self.regs.video_mode_bits())
    }

    /// Returns an immutable slice of the 96 KiB VRAM.
    #[inline]
    pub fn vram(&self) -> &[u8] {
        &self.vram
    }

    /// Returns a mutable slice of the 96 KiB VRAM.
    #[inline]
    pub fn vram_mut(&mut self) -> &mut [u8] {
        &mut self.vram
    }

    /// Returns an immutable slice of the 1 KiB PRAM.
    #[inline]
    pub fn pram(&self) -> &[u8] {
        &self.pram
    }

    /// Returns a mutable slice of the 1 KiB PRAM.
    #[inline]
    pub fn pram_mut(&mut self) -> &mut [u8] {
        &mut self.pram
    }

    /// Returns an immutable slice of the 1 KiB OAM.
    #[inline]
    pub fn oam(&self) -> &[u8] {
        &self.oam
    }

    /// Returns a mutable slice of the 1 KiB OAM.
    #[inline]
    pub fn oam_mut(&mut self) -> &mut [u8] {
        &mut self.oam
    }

    /// Returns the `240x160` RGB555 framebuffer slice.
    #[inline]
    pub fn framebuffer_rgb555(&self) -> &[u16] {
        &self.framebuffer
    }

    /// Reads an 8-bit value from PRAM (`offset < 1024`).
    pub fn read_pram_u8(&self, offset: usize) -> Result<u8, GbaError> {
        self.pram.get(offset).copied().ok_or(GbaError::BusFault {
            address: crate::types::PRAM_BASE + offset as u32,
        })
    }

    /// Writes an 8-bit value to PRAM following GBA halfword-duplication semantics.
    pub fn write_pram_u8(&mut self, offset: usize, value: u8) -> Result<(), GbaError> {
        if offset >= PRAM_SIZE {
            return Err(GbaError::BusFault {
                address: crate::types::PRAM_BASE + offset as u32,
            });
        }
        let even = offset & !1;
        self.pram[even] = value;
        self.pram[even + 1] = value;
        Ok(())
    }

    /// Reads an aligned 16-bit value from PRAM (`offset < 1024`).
    pub fn read_pram_u16(&self, offset: usize) -> Result<u16, GbaError> {
        check_alignment(offset as u32, 2)?;
        read_le_u16(&self.pram, offset).map_err(|_| GbaError::BusFault {
            address: crate::types::PRAM_BASE + offset as u32,
        })
    }

    /// Writes an aligned 16-bit value to PRAM (`offset < 1024`).
    pub fn write_pram_u16(&mut self, offset: usize, value: u16) -> Result<(), GbaError> {
        check_alignment(offset as u32, 2)?;
        write_le_u16(&mut self.pram, offset, value).map_err(|_| GbaError::BusFault {
            address: crate::types::PRAM_BASE + offset as u32,
        })
    }

    /// Reads an aligned 32-bit value from PRAM (`offset < 1024`).
    pub fn read_pram_u32(&self, offset: usize) -> Result<u32, GbaError> {
        check_alignment(offset as u32, 4)?;
        read_le_u32(&self.pram, offset).map_err(|_| GbaError::BusFault {
            address: crate::types::PRAM_BASE + offset as u32,
        })
    }

    /// Writes an aligned 32-bit value to PRAM (`offset < 1024`).
    pub fn write_pram_u32(&mut self, offset: usize, value: u32) -> Result<(), GbaError> {
        check_alignment(offset as u32, 4)?;
        write_le_u32(&mut self.pram, offset, value).map_err(|_| GbaError::BusFault {
            address: crate::types::PRAM_BASE + offset as u32,
        })
    }

    /// Reads an 8-bit value from VRAM (`offset < 96 KiB`).
    pub fn read_vram_u8(&self, offset: usize) -> Result<u8, GbaError> {
        self.vram.get(offset).copied().ok_or(GbaError::BusFault {
            address: crate::types::VRAM_BASE + offset as u32,
        })
    }

    /// Writes an 8-bit value to VRAM (BG/bitmap halfword duplication; OBJ VRAM ignores 8-bit writes).
    pub fn write_vram_u8(&mut self, offset: usize, value: u8) -> Result<(), GbaError> {
        if offset >= VRAM_SIZE {
            return Err(GbaError::BusFault {
                address: crate::types::VRAM_BASE + offset as u32,
            });
        }
        let obj_boundary = if self.regs.video_mode_bits() >= 3 {
            0x1_4000
        } else {
            0x1_0000
        };
        if offset < obj_boundary {
            let even = offset & !1;
            self.vram[even] = value;
            self.vram[even + 1] = value;
        }
        Ok(())
    }

    /// Reads an aligned 16-bit value from VRAM (`offset < 96 KiB`).
    pub fn read_vram_u16(&self, offset: usize) -> Result<u16, GbaError> {
        check_alignment(offset as u32, 2)?;
        read_le_u16(&self.vram, offset).map_err(|_| GbaError::BusFault {
            address: crate::types::VRAM_BASE + offset as u32,
        })
    }

    /// Writes an aligned 16-bit value to VRAM (`offset < 96 KiB`).
    pub fn write_vram_u16(&mut self, offset: usize, value: u16) -> Result<(), GbaError> {
        check_alignment(offset as u32, 2)?;
        write_le_u16(&mut self.vram, offset, value).map_err(|_| GbaError::BusFault {
            address: crate::types::VRAM_BASE + offset as u32,
        })
    }

    /// Reads an aligned 32-bit value from VRAM (`offset < 96 KiB`).
    pub fn read_vram_u32(&self, offset: usize) -> Result<u32, GbaError> {
        check_alignment(offset as u32, 4)?;
        read_le_u32(&self.vram, offset).map_err(|_| GbaError::BusFault {
            address: crate::types::VRAM_BASE + offset as u32,
        })
    }

    /// Writes an aligned 32-bit value to VRAM (`offset < 96 KiB`).
    pub fn write_vram_u32(&mut self, offset: usize, value: u32) -> Result<(), GbaError> {
        check_alignment(offset as u32, 4)?;
        write_le_u32(&mut self.vram, offset, value).map_err(|_| GbaError::BusFault {
            address: crate::types::VRAM_BASE + offset as u32,
        })
    }

    /// Reads an aligned 16-bit value from OAM (`offset < 1024`).
    pub fn read_oam_u16(&self, offset: usize) -> Result<u16, GbaError> {
        check_alignment(offset as u32, 2)?;
        read_le_u16(&self.oam, offset).map_err(|_| GbaError::BusFault {
            address: crate::types::OAM_BASE + offset as u32,
        })
    }

    /// Writes an aligned 16-bit value to OAM (`offset < 1024`).
    pub fn write_oam_u16(&mut self, offset: usize, value: u16) -> Result<(), GbaError> {
        check_alignment(offset as u32, 2)?;
        write_le_u16(&mut self.oam, offset, value).map_err(|_| GbaError::BusFault {
            address: crate::types::OAM_BASE + offset as u32,
        })
    }

    /// Reads an aligned 32-bit value from OAM (`offset < 1024`).
    pub fn read_oam_u32(&self, offset: usize) -> Result<u32, GbaError> {
        check_alignment(offset as u32, 4)?;
        read_le_u32(&self.oam, offset).map_err(|_| GbaError::BusFault {
            address: crate::types::OAM_BASE + offset as u32,
        })
    }

    /// Writes an aligned 32-bit value to OAM (`offset < 1024`).
    pub fn write_oam_u32(&mut self, offset: usize, value: u32) -> Result<(), GbaError> {
        check_alignment(offset as u32, 4)?;
        write_le_u32(&mut self.oam, offset, value).map_err(|_| GbaError::BusFault {
            address: crate::types::OAM_BASE + offset as u32,
        })
    }

    /// Reads an aligned 16-bit PPU MMIO register (`0x0400_0000`–`0x0400_005E`).
    pub fn read_mmio_u16(&self, addr: u32) -> Result<u16, GbaError> {
        self.regs.read_u16(addr)
    }

    /// Writes an aligned 16-bit PPU MMIO register and updates `DISPSTAT` VCount match flag.
    pub fn write_mmio_u16(&mut self, addr: u32, value: u16) -> Result<(), GbaError> {
        self.regs.write_u16(addr, value)?;
        self.sync_dispstat_flags();
        Ok(())
    }

    /// Reads an aligned 32-bit PPU MMIO register (`0x0400_0000`–`0x0400_005C`).
    pub fn read_mmio_u32(&self, addr: u32) -> Result<u32, GbaError> {
        self.regs.read_u32(addr)
    }

    /// Writes an aligned 32-bit PPU MMIO register and updates `DISPSTAT` VCount match flag.
    pub fn write_mmio_u32(&mut self, addr: u32, value: u32) -> Result<(), GbaError> {
        self.regs.write_u32(addr, value)?;
        self.sync_dispstat_flags();
        Ok(())
    }

    /// Reads an OAM affine parameter matrix (`0..32`) into a `sprite-oam` [`AffineParams`].
    pub fn read_oam_affine(&self, slot: usize) -> Result<AffineParams, GbaError> {
        if slot >= OAM_AFFINE_COUNT {
            return Err(GbaError::InvalidAffineSlot { slot });
        }
        let base = slot * 32;
        Ok(AffineParams {
            pa: self.read_oam_u16(base + 6)? as i16,
            pb: self.read_oam_u16(base + 14)? as i16,
            pc: self.read_oam_u16(base + 22)? as i16,
            pd: self.read_oam_u16(base + 30)? as i16,
        })
    }

    /// Exports one 16-color 4bpp BG palette bank (`0..16`) or the full 256-color BG palette
    /// (`bank == None`) into a `palette-indexed` [`Palette`].
    pub fn export_bg_palette(&self, bank: Option<u8>) -> Result<Palette, GbaError> {
        let mut colors = [Rgba8::default(); 256];
        match bank {
            Some(b) => {
                if b >= 16 {
                    return Err(GbaError::InvalidPaletteIndex {
                        index: usize::from(b),
                    });
                }
                let start = usize::from(b) * 16;
                for (i, slot) in colors.iter_mut().enumerate().take(16) {
                    let c555 = self.pram_color_raw((start + i) * 2);
                    *slot = rgb555_to_rgba8(c555);
                }
                Palette::from_colors(BitDepth::Bpp4, &colors[..16]).map_err(|_| {
                    GbaError::InvalidPaletteIndex {
                        index: usize::from(b),
                    }
                })
            }
            None => {
                for (i, slot) in colors.iter_mut().enumerate() {
                    *slot = rgb555_to_rgba8(self.pram_color_raw(i * 2));
                }
                Palette::from_colors(BitDepth::Bpp8, &colors)
                    .map_err(|_| GbaError::InvalidPaletteIndex { index: 0 })
            }
        }
    }

    /// Blends two 15-bit GBA RGB555 colors using `paint-palette-blend` [`BlendMode`] and alpha `0..=255`.
    #[inline]
    pub fn blend_rgb555_with_mode(mode: BlendMode, top: u16, bot: u16, alpha: u8) -> u16 {
        let top_rgba = rgb555_to_rgba8(top);
        let bot_rgba = rgb555_to_rgba8(bot);
        let mixed = blend_pixel(mode, top_rgba, bot_rgba, alpha);
        crate::types::rgba8_to_rgb555(mixed[0], mixed[1], mixed[2])
    }

    /// Advances the GBA LCD controller by `cycles` (`1..=MAX_STEP_CYCLES`).
    ///
    /// Bounded against `CWE-400`/`CWE-835` and atomic on `Err`: if `cycles == 0`
    /// or `cycles > MAX_STEP_CYCLES`, no PPU state is modified.
    ///
    /// Executes with **zero heap allocations**.
    pub fn step_cycles(&mut self, cycles: u32) -> Result<PpuStepResult, GbaError> {
        if cycles == 0 || cycles > MAX_STEP_CYCLES {
            return Err(GbaError::InvalidStepCycles { cycles });
        }

        let mut remaining = cycles;
        let mut out = PpuStepResult {
            cycles_stepped: cycles,
            ..PpuStepResult::default()
        };

        while remaining > 0 {
            let cur_dot = u32::from(self.dot);
            let next_boundary = if cur_dot < u32::from(HDRAW_CYCLES) {
                u32::from(HDRAW_CYCLES)
            } else {
                CYCLES_PER_SCANLINE
            };
            let chunk = remaining.min(next_boundary - cur_dot);
            let new_dot = cur_dot + chunk;
            remaining -= chunk;

            if cur_dot < u32::from(HDRAW_CYCLES) && new_dot == u32::from(HDRAW_CYCLES) {
                // Entering HBlank on the current scanline.
                self.dot = HDRAW_CYCLES;
                if self.regs.vcount < VISIBLE_SCANLINES {
                    self.render_scanline(self.regs.vcount);
                    self.regs.advance_affine_scanline();
                    out.trigger_hblank_dma = true;
                }
                out.hblank_events += 1;
                if self.regs.hblank_irq_enabled() {
                    out.irq_flags |= IRQ_HBLANK;
                }
                self.sync_dispstat_flags();
            } else if new_dot == CYCLES_PER_SCANLINE {
                // Advancing to dot 0 of the next scanline.
                self.dot = 0;
                self.regs.vcount += 1;
                if self.regs.vcount >= TOTAL_SCANLINES {
                    self.regs.vcount = 0;
                    self.frame_count = self.frame_count.saturating_add(1);
                    out.frames_completed += 1;
                    self.regs.reload_affine_refs();
                } else if self.regs.vcount == VISIBLE_SCANLINES {
                    out.vblank_events += 1;
                    out.trigger_vblank_dma = true;
                    if self.regs.vblank_irq_enabled() {
                        out.irq_flags |= IRQ_VBLANK;
                    }
                    self.regs.reload_affine_refs();
                }
                if self.regs.vcount == self.regs.lyc() && self.regs.vcount_irq_enabled() {
                    out.irq_flags |= IRQ_VCOUNT;
                }
                self.sync_dispstat_flags();
            } else {
                self.dot = new_dot as u16;
                self.sync_dispstat_flags();
            }
        }

        Ok(out)
    }

    /// Blits the internal `240x160` RGB555 framebuffer into a caller-owned
    /// `PixelContainer(240, 160)` with **zero heap allocations**.
    pub fn blit_to_pixel_container(&self, target: &mut PixelContainer) -> Result<(), GbaError> {
        if target.width != LCD_WIDTH as u32
            || target.height != LCD_HEIGHT as u32
            || target.data.len() != FRAME_RGBA_BYTES
        {
            return Err(GbaError::InvalidFramebufferSize {
                width: target.width,
                height: target.height,
                byte_len: target.data.len(),
            });
        }
        self.blit_rgba_into(&mut target.data)
    }

    /// Blits the internal `240x160` RGB555 framebuffer into a caller-owned
    /// `153_600`-byte RGBA8 slice with **zero heap allocations**.
    pub fn blit_rgba_into(&self, dst_rgba: &mut [u8]) -> Result<(), GbaError> {
        if dst_rgba.len() != FRAME_RGBA_BYTES {
            return Err(GbaError::InvalidFramebufferSize {
                width: LCD_WIDTH as u32,
                height: LCD_HEIGHT as u32,
                byte_len: dst_rgba.len(),
            });
        }
        let (chunks, _) = dst_rgba.as_chunks_mut::<4>();
        for (pixel_out, &rgb555) in chunks.iter_mut().zip(self.framebuffer.iter()) {
            *pixel_out = rgb555_to_rgba8(rgb555);
        }
        Ok(())
    }

    /// Renders a single visible scanline (`0..=159`) directly into the internal RGB555 framebuffer.
    pub fn render_scanline(&mut self, y: u16) {
        if y >= VISIBLE_SCANLINES {
            return;
        }
        let row_start = usize::from(y) * LCD_WIDTH;
        let row_end = row_start + LCD_WIDTH;

        if self.regs.forced_blank() {
            self.framebuffer[row_start..row_end].fill(0x7FFF);
            return;
        }

        let mode = self.regs.video_mode_bits();
        if mode > 5 {
            let backdrop = self.backdrop_color();
            self.framebuffer[row_start..row_end].fill(backdrop);
            return;
        }

        self.bg_scratch.fill(0);
        match mode {
            0 => {
                for bg in 0..4 {
                    if self.regs.bg_enabled(bg) {
                        self.render_text_bg(bg, y);
                    }
                }
            }
            1 => {
                if self.regs.bg_enabled(0) {
                    self.render_text_bg(0, y);
                }
                if self.regs.bg_enabled(1) {
                    self.render_text_bg(1, y);
                }
                if self.regs.bg_enabled(2) {
                    self.render_affine_bg(2);
                }
            }
            2 => {
                if self.regs.bg_enabled(2) {
                    self.render_affine_bg(2);
                }
                if self.regs.bg_enabled(3) {
                    self.render_affine_bg(3);
                }
            }
            3 => {
                if self.regs.bg_enabled(2) {
                    self.render_mode3_bg2(y);
                }
            }
            4 => {
                if self.regs.bg_enabled(2) {
                    self.render_mode4_bg2(y);
                }
            }
            _ => {
                if self.regs.bg_enabled(2) {
                    self.render_mode5_bg2(y);
                }
            }
        }

        if self.regs.obj_enabled() {
            self.render_oam_scanline(y);
        } else {
            self.obj_pixels.fill(0);
            self.obj_prio.fill(4);
            self.obj_semi.fill(0);
            self.obj_win.fill(0);
        }

        self.compose_scanline(y);
    }

    #[inline]
    fn sync_dispstat_flags(&mut self) {
        let mut status = self.regs.dispstat & !0x0007;
        // GBA hardware sets VBlank flag on scanlines 160..=226 (cleared on line 227).
        if self.regs.vcount >= VISIBLE_SCANLINES && self.regs.vcount < TOTAL_SCANLINES - 1 {
            status |= 1 << 0;
        }
        if self.dot >= HDRAW_CYCLES {
            status |= 1 << 1;
        }
        if self.regs.vcount == self.regs.lyc() {
            status |= 1 << 2;
        }
        self.regs.dispstat = status;
    }

    #[inline]
    fn pram_color_raw(&self, byte_offset: usize) -> u16 {
        if byte_offset + 1 < self.pram.len() {
            u16::from_le_bytes([self.pram[byte_offset], self.pram[byte_offset + 1]]) & 0x7FFF
        } else {
            0
        }
    }

    #[inline]
    fn backdrop_color(&self) -> u16 {
        self.pram_color_raw(0)
    }

    fn render_text_bg(&mut self, bg: usize, y: u16) {
        let ctl = BgControl::from_raw(self.regs.bgcnt[bg]);
        let (map_w, map_h) = match ctl.screen_size {
            0 => (256_usize, 256_usize),
            1 => (512_usize, 256_usize),
            2 => (256_usize, 512_usize),
            _ => (512_usize, 512_usize),
        };
        let char_base = usize::from(ctl.char_base_block) * 16_384;
        let screen_base = usize::from(ctl.screen_base_block) * 2_048;
        let hofs = usize::from(self.regs.bghofs[bg]);
        let vofs = usize::from(self.regs.bgvofs[bg]);
        let py = (usize::from(y) + vofs) & (map_h - 1);
        let ty = py / 8;
        let fy = py % 8;
        let block_y = ty / 32;
        let local_ty = ty % 32;
        let dst_offset = bg * LCD_WIDTH;

        for x in 0..LCD_WIDTH {
            let px = (x + hofs) & (map_w - 1);
            let tx = px / 8;
            let fx = px % 8;
            let block_x = tx / 32;
            let local_tx = tx % 32;
            let block_idx = match ctl.screen_size {
                0 => 0,
                1 => block_x,
                2 => block_y,
                _ => block_y * 2 + block_x,
            };
            let map_addr = screen_base + block_idx * 2_048 + (local_ty * 32 + local_tx) * 2;
            if map_addr + 1 >= 0x1_0000 {
                continue;
            }
            let entry = u16::from_le_bytes([self.vram[map_addr], self.vram[map_addr + 1]]);
            let tile_id = usize::from(entry & 0x03FF);
            let hflip = (entry & (1 << 10)) != 0;
            let vflip = (entry & (1 << 11)) != 0;
            let pal_bank = usize::from((entry >> 12) & 0xF);
            let sx = if hflip { 7 - fx } else { fx };
            let sy = if vflip { 7 - fy } else { fy };

            if ctl.is_8bpp {
                let tile_addr = char_base + tile_id * 64 + sy * 8 + sx;
                if tile_addr < 0x1_0000 {
                    let idx = usize::from(self.vram[tile_addr]);
                    if idx != 0 {
                        self.bg_scratch[dst_offset + x] = self.pram_color_raw(idx * 2) | OPAQUE_BIT;
                    }
                }
            } else {
                let tile_addr = char_base + tile_id * 32 + sy * 4 + (sx / 2);
                if tile_addr < 0x1_0000 {
                    let byte = self.vram[tile_addr];
                    let nibble = if (sx & 1) == 0 {
                        usize::from(byte & 0x0F)
                    } else {
                        usize::from(byte >> 4)
                    };
                    if nibble != 0 {
                        let idx = pal_bank * 16 + nibble;
                        self.bg_scratch[dst_offset + x] = self.pram_color_raw(idx * 2) | OPAQUE_BIT;
                    }
                }
            }
        }
    }

    fn render_affine_bg(&mut self, bg: usize) {
        let ctl = BgControl::from_raw(self.regs.bgcnt[bg]);
        let size_px = 128_i32 << ctl.screen_size;
        let tiles_per_row = (size_px / 8) as usize;
        let char_base = usize::from(ctl.char_base_block) * 16_384;
        let screen_base = usize::from(ctl.screen_base_block) * 2_048;
        let (ref_x, ref_y, pa, pc) = if bg == 2 {
            (
                self.regs.bg2_ref_x,
                self.regs.bg2_ref_y,
                i32::from(self.regs.bg2_pa),
                i32::from(self.regs.bg2_pc),
            )
        } else {
            (
                self.regs.bg3_ref_x,
                self.regs.bg3_ref_y,
                i32::from(self.regs.bg3_pa),
                i32::from(self.regs.bg3_pc),
            )
        };
        let dst_offset = bg * LCD_WIDTH;

        for x in 0..LCD_WIDTH {
            let cur_x = ref_x.wrapping_add(pa.wrapping_mul(x as i32));
            let cur_y = ref_y.wrapping_add(pc.wrapping_mul(x as i32));
            let mut tx_px = cur_x >> 8;
            let mut ty_px = cur_y >> 8;
            if ctl.wraparound {
                tx_px = tx_px.rem_euclid(size_px);
                ty_px = ty_px.rem_euclid(size_px);
            } else if tx_px < 0 || tx_px >= size_px || ty_px < 0 || ty_px >= size_px {
                continue;
            }
            let ux = tx_px as usize;
            let uy = ty_px as usize;
            let map_addr = screen_base + (uy / 8) * tiles_per_row + (ux / 8);
            if map_addr >= 0x1_0000 {
                continue;
            }
            let tile_id = usize::from(self.vram[map_addr]);
            let tile_addr = char_base + tile_id * 64 + (uy % 8) * 8 + (ux % 8);
            if tile_addr < 0x1_0000 {
                let idx = usize::from(self.vram[tile_addr]);
                if idx != 0 {
                    self.bg_scratch[dst_offset + x] = self.pram_color_raw(idx * 2) | OPAQUE_BIT;
                }
            }
        }
    }

    fn render_mode3_bg2(&mut self, y: u16) {
        let row_base = usize::from(y) * LCD_WIDTH * 2;
        let dst_offset = 2 * LCD_WIDTH;
        for x in 0..LCD_WIDTH {
            let addr = row_base + x * 2;
            let c = u16::from_le_bytes([self.vram[addr], self.vram[addr + 1]]) & 0x7FFF;
            self.bg_scratch[dst_offset + x] = c | OPAQUE_BIT;
        }
    }

    fn render_mode4_bg2(&mut self, y: u16) {
        let frame_base = if self.regs.frame_select() {
            0xA000_usize
        } else {
            0
        };
        let row_base = frame_base + usize::from(y) * LCD_WIDTH;
        let dst_offset = 2 * LCD_WIDTH;
        for x in 0..LCD_WIDTH {
            let idx = usize::from(self.vram[row_base + x]);
            if idx != 0 {
                self.bg_scratch[dst_offset + x] = self.pram_color_raw(idx * 2) | OPAQUE_BIT;
            }
        }
    }

    fn render_mode5_bg2(&mut self, y: u16) {
        if y >= 128 {
            return;
        }
        let frame_base = if self.regs.frame_select() {
            0xA000_usize
        } else {
            0
        };
        let row_base = frame_base + usize::from(y) * 160 * 2;
        let dst_offset = 2 * LCD_WIDTH;
        for x in 0..160 {
            let addr = row_base + x * 2;
            let c = u16::from_le_bytes([self.vram[addr], self.vram[addr + 1]]) & 0x7FFF;
            self.bg_scratch[dst_offset + x] = c | OPAQUE_BIT;
        }
    }

    fn render_oam_scanline(&mut self, y: u16) {
        self.obj_pixels.fill(0);
        self.obj_prio.fill(4);
        self.obj_semi.fill(0);
        self.obj_win.fill(0);

        let one_d = self.regs.obj_1d_mapping();
        let bitmap_mode = self.regs.video_mode_bits() >= 3;

        for slot in 0..OAM_SPRITE_COUNT {
            let base = slot * 8;
            let attr0 = u16::from_le_bytes([self.oam[base], self.oam[base + 1]]);
            let attr1 = u16::from_le_bytes([self.oam[base + 2], self.oam[base + 3]]);
            let attr2 = u16::from_le_bytes([self.oam[base + 4], self.oam[base + 5]]);

            let affine = (attr0 & (1 << 8)) != 0;
            let double_or_disable = (attr0 & (1 << 9)) != 0;
            if !affine && double_or_disable {
                continue;
            }
            let obj_mode = (attr0 >> 10) & 0x3;
            if obj_mode == 3 {
                continue;
            }

            let shape = match (attr0 >> 14) & 0x3 {
                0 => SpriteShape::Square,
                1 => SpriteShape::Wide,
                2 => SpriteShape::Tall,
                _ => continue,
            };
            let size = match (attr1 >> 14) & 0x3 {
                0 => SpriteSize::Size0,
                1 => SpriteSize::Size1,
                2 => SpriteSize::Size2,
                _ => SpriteSize::Size3,
            };
            let (spr_w, spr_h) = shape.dimensions(size);
            let box_w = if affine && double_or_disable {
                spr_w * 2
            } else {
                spr_w
            };
            let box_h = if affine && double_or_disable {
                spr_h * 2
            } else {
                spr_h
            };

            let y_raw = i32::from(attr0 & 0x00FF);
            let dy = (i32::from(y) - y_raw).rem_euclid(256);
            if dy >= box_h as i32 {
                continue;
            }

            let mut x_start = i32::from(attr1 & 0x01FF);
            if x_start >= 256 {
                x_start -= 512;
            }

            let tile_num = usize::from(attr2 & 0x03FF);
            if bitmap_mode && tile_num < 512 {
                continue;
            }
            let prio = ((attr2 >> 10) & 0x3) as u8;
            let pal_bank = usize::from((attr2 >> 12) & 0xF);
            let is_8bpp = (attr0 & (1 << 13)) != 0;
            let tiles_per_spr_row = (spr_w as usize) / 8;

            let affine_params = if affine {
                let aff_idx = usize::from((attr1 >> 9) & 0x1F);
                let ab = aff_idx * 32;
                Some(AffineParams {
                    pa: i16::from_le_bytes([self.oam[ab + 6], self.oam[ab + 7]]),
                    pb: i16::from_le_bytes([self.oam[ab + 14], self.oam[ab + 15]]),
                    pc: i16::from_le_bytes([self.oam[ab + 22], self.oam[ab + 23]]),
                    pd: i16::from_le_bytes([self.oam[ab + 30], self.oam[ab + 31]]),
                })
            } else {
                None
            };
            let hflip = !affine && (attr1 & (1 << 12)) != 0;
            let vflip = !affine && (attr1 & (1 << 13)) != 0;

            for sx_box in 0..box_w {
                let screen_x = x_start + sx_box as i32;
                if !(0..LCD_WIDTH as i32).contains(&screen_x) {
                    continue;
                }
                let ux = screen_x as usize;

                let (tx, ty) = if let Some(aff) = affine_params {
                    let dx = sx_box as i32 - (box_w as i32 / 2);
                    let dy_c = dy - (box_h as i32 / 2);
                    let rx = ((i32::from(aff.pa) * dx + i32::from(aff.pb) * dy_c) >> 8)
                        + (spr_w as i32 / 2);
                    let ry = ((i32::from(aff.pc) * dx + i32::from(aff.pd) * dy_c) >> 8)
                        + (spr_h as i32 / 2);
                    if rx < 0 || rx >= spr_w as i32 || ry < 0 || ry >= spr_h as i32 {
                        continue;
                    }
                    (rx as usize, ry as usize)
                } else {
                    let rx = if hflip {
                        spr_w as usize - 1 - sx_box as usize
                    } else {
                        sx_box as usize
                    };
                    let ry = if vflip {
                        spr_h as usize - 1 - dy as usize
                    } else {
                        dy as usize
                    };
                    (rx, ry)
                };

                let tile_x = tx / 8;
                let tile_y = ty / 8;
                let px = tx % 8;
                let py = ty % 8;

                let tile_offset = if one_d {
                    let step = if is_8bpp { 2 } else { 1 };
                    tile_num + (tile_y * tiles_per_spr_row + tile_x) * step
                } else {
                    let step = if is_8bpp { 2 } else { 1 };
                    tile_num + tile_y * 32 + tile_x * step
                };
                let tile_byte_base = 0x1_0000 + (tile_offset & 0x03FF) * 32;

                let color_idx = if is_8bpp {
                    let addr = tile_byte_base + py * 8 + px;
                    if addr >= VRAM_SIZE {
                        continue;
                    }
                    usize::from(self.vram[addr])
                } else {
                    let addr = tile_byte_base + py * 4 + (px / 2);
                    if addr >= VRAM_SIZE {
                        continue;
                    }
                    let byte = self.vram[addr];
                    let nibble = if (px & 1) == 0 {
                        usize::from(byte & 0x0F)
                    } else {
                        usize::from(byte >> 4)
                    };
                    if nibble == 0 {
                        0
                    } else {
                        pal_bank * 16 + nibble
                    }
                };

                if color_idx == 0 {
                    continue;
                }

                if obj_mode == 2 {
                    self.obj_win[ux] = 1;
                    continue;
                }

                if prio < self.obj_prio[ux] {
                    // OBJ palette starts at PRAM offset 512 (entry 256).
                    let pram_off = 512 + color_idx * 2;
                    self.obj_pixels[ux] = self.pram_color_raw(pram_off) | OPAQUE_BIT;
                    self.obj_prio[ux] = prio;
                    self.obj_semi[ux] = if obj_mode == 1 { 1 } else { 0 };
                }
            }
        }
    }

    fn window_flags_for_pixel(&self, x: u16, y: u16) -> u8 {
        if !self.regs.any_window_enabled() {
            return 0x3F;
        }
        if self.regs.win0_enabled()
            && in_window_range(x, self.regs.win0h)
            && in_window_range(y, self.regs.win0v)
        {
            return (self.regs.winin & 0x3F) as u8;
        }
        if self.regs.win1_enabled()
            && in_window_range(x, self.regs.win1h)
            && in_window_range(y, self.regs.win1v)
        {
            return ((self.regs.winin >> 8) & 0x3F) as u8;
        }
        if self.regs.obj_win_enabled() && self.obj_win[usize::from(x)] != 0 {
            return ((self.regs.winout >> 8) & 0x3F) as u8;
        }
        (self.regs.winout & 0x3F) as u8
    }

    fn compose_scanline(&mut self, y: u16) {
        let backdrop = self.backdrop_color();
        let row_start = usize::from(y) * LCD_WIDTH;
        let bg_prios = [
            BgControl::from_raw(self.regs.bgcnt[0]).priority,
            BgControl::from_raw(self.regs.bgcnt[1]).priority,
            BgControl::from_raw(self.regs.bgcnt[2]).priority,
            BgControl::from_raw(self.regs.bgcnt[3]).priority,
        ];
        let effect = self.regs.blend_effect();
        let eva = self.regs.eva();
        let evb = self.regs.evb();
        let evy = self.regs.evy();
        let bldcnt = self.regs.bldcnt;

        for x in 0..LCD_WIDTH {
            let win_flags = self.window_flags_for_pixel(x as u16, y);

            let mut top_color = backdrop;
            let mut top_layer = LAYER_BD;
            let mut top_prio = 4_u8;
            let mut top_semi = false;

            let mut bot_color = backdrop;
            let mut bot_layer = LAYER_BD;
            let mut bot_prio = 4_u8;

            // Check OBJ first (for equal priority, OBJ is in front of BG0..BG3).
            if (win_flags & (1 << LAYER_OBJ)) != 0 {
                let obj_c = self.obj_pixels[x];
                if (obj_c & OPAQUE_BIT) != 0 {
                    top_color = obj_c & 0x7FFF;
                    top_layer = LAYER_OBJ;
                    top_prio = self.obj_prio[x];
                    top_semi = self.obj_semi[x] != 0;
                }
            }

            // Check BG0..BG3 in ascending order so lower BG index wins on equal priority.
            for (bg, &prio) in bg_prios.iter().enumerate() {
                if (win_flags & (1 << bg)) == 0 {
                    continue;
                }
                let raw = self.bg_scratch[bg * LCD_WIDTH + x];
                if (raw & OPAQUE_BIT) == 0 {
                    continue;
                }
                let color = raw & 0x7FFF;
                if prio < top_prio {
                    bot_color = top_color;
                    bot_layer = top_layer;
                    bot_prio = top_prio;

                    top_color = color;
                    top_layer = bg as u8;
                    top_prio = prio;
                    top_semi = false;
                } else if prio < bot_prio {
                    bot_color = color;
                    bot_layer = bg as u8;
                    bot_prio = prio;
                }
            }

            let allow_effect = (win_flags & (1 << 5)) != 0;
            let first_match = (bldcnt & (1 << top_layer)) != 0;
            let second_match = (bldcnt & (1 << (8 + bot_layer))) != 0;

            let final_color = if top_semi && second_match {
                alpha_blend_rgb555(top_color, bot_color, eva, evb)
            } else if allow_effect && first_match {
                match effect {
                    BlendEffect::EffectNone => top_color,
                    BlendEffect::AlphaBlend => {
                        if second_match {
                            alpha_blend_rgb555(top_color, bot_color, eva, evb)
                        } else {
                            top_color
                        }
                    }
                    BlendEffect::BrightnessIncrease => brighten_rgb555(top_color, evy),
                    BlendEffect::BrightnessDecrease => darken_rgb555(top_color, evy),
                }
            } else {
                top_color
            };

            self.framebuffer[row_start + x] = final_color;
        }
    }
}

#[inline]
const fn in_window_range(coord: u16, reg: u16) -> bool {
    let start = reg >> 8;
    let end = reg & 0xFF;
    if start <= end {
        coord >= start && coord < end
    } else {
        coord >= start || coord < end
    }
}

#[inline]
const fn alpha_blend_rgb555(top: u16, bot: u16, eva: u16, evb: u16) -> u16 {
    let r1 = top & 0x1F;
    let g1 = (top >> 5) & 0x1F;
    let b1 = (top >> 10) & 0x1F;

    let r2 = bot & 0x1F;
    let g2 = (bot >> 5) & 0x1F;
    let b2 = (bot >> 10) & 0x1F;

    let r = (r1 * eva + r2 * evb) >> 4;
    let g = (g1 * eva + g2 * evb) >> 4;
    let b = (b1 * eva + b2 * evb) >> 4;

    let rc = if r > 31 { 31 } else { r };
    let gc = if g > 31 { 31 } else { g };
    let bc = if b > 31 { 31 } else { b };
    rc | (gc << 5) | (bc << 10)
}

#[inline]
const fn brighten_rgb555(top: u16, evy: u16) -> u16 {
    let r = top & 0x1F;
    let g = (top >> 5) & 0x1F;
    let b = (top >> 10) & 0x1F;

    let ro = r + (((31 - r) * evy) >> 4);
    let go = g + (((31 - g) * evy) >> 4);
    let bo = b + (((31 - b) * evy) >> 4);
    ro | (go << 5) | (bo << 10)
}

#[inline]
const fn darken_rgb555(top: u16, evy: u16) -> u16 {
    let r = top & 0x1F;
    let g = (top >> 5) & 0x1F;
    let b = (top >> 10) & 0x1F;

    let ro = r - ((r * evy) >> 4);
    let go = g - ((g * evy) >> 4);
    let bo = b - ((b * evy) >> 4);
    ro | (go << 5) | (bo << 10)
}
