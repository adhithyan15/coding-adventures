//! LR35902 / DMG Pixel Processing Unit (PPU) core state machine and renderer.

use palette_indexed::{Palette, PixelContainer};

use crate::palette::{blit_dmg_shades_to_container, DmgPalettePreset};
use crate::{
    advance_scanline_ly, compute_mode3_dots, validate_ppu_timing, validate_step_budget,
    window_triggers_on_line,
};

/// Visible LCD width in pixels.
pub const LCD_WIDTH: u16 = 160;
/// Visible LCD height in pixels.
pub const LCD_HEIGHT: u16 = 144;
/// Total pixels in the `160x144` DMG LCD framebuffer.
pub const FRAME_PIXEL_COUNT: usize = 160 * 144;
/// Size of DMG Video RAM (`$8000..=$9FFF`) in bytes.
pub const VRAM_SIZE: usize = 8_192;
/// Size of Object Attribute Memory (`$FE00..=$FE9F`) in bytes.
pub const OAM_SIZE: usize = 160;
/// Total number of hardware sprites in OAM.
pub const OAM_SPRITE_COUNT: usize = 40;
/// Maximum sprites evaluated per scanline.
pub const MAX_SPRITES_PER_SCANLINE: usize = 10;
/// Number of visible scanlines (`0..=143`).
pub const SCANLINES_VISIBLE: u8 = 144;
/// Total scanlines per frame (`0..=153`).
pub const SCANLINES_PER_FRAME: u8 = 154;
/// T-cycles (dots) per scanline.
pub const DOTS_PER_SCANLINE: u16 = 456;
/// T-cycles (dots) per complete frame (`154 * 456`).
pub const CYCLES_PER_FRAME: u32 = 70_224;
/// Duration of Mode 2 (OAM Search) in T-cycles.
pub const OAM_SEARCH_DOTS: u16 = 80;
/// Base duration of Mode 3 (Pixel Transfer) in T-cycles.
pub const MODE3_BASE_DOTS: u16 = 172;
/// Duration of an `$FF46` OAM DMA transfer in T-cycles.
pub const DMA_TRANSFER_CYCLES: u16 = 640;
/// Maximum T-cycles accepted by a single `ppu_step_cycles` call (CWE-400).
pub const MAX_STEP_CYCLES: u64 = 1_000_000;

const MMIO_START: u16 = 0xFF40;
const MMIO_END: u16 = 0xFF4B;
const VRAM_START: u16 = 0x8000;
const VRAM_END: u16 = 0x9FFF;
const OAM_START: u16 = 0xFE00;
const OAM_END: u16 = 0xFE9F;

/// Error conditions returned by the Game Boy PPU simulator and Z80 bridge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameBoyPpuError {
    /// Step budget exceeded `MAX_STEP_CYCLES`.
    StepBudgetExceeded {
        /// Requested cycles.
        requested: u64,
        /// Maximum allowed cycles per call.
        limit: u64,
    },
    /// Scanline `LY` is out of range (`>= 154`).
    InvalidScanline {
        /// Offending `LY` value.
        ly: u8,
    },
    /// Scanline dot counter is out of range (`>= 456`).
    InvalidDot {
        /// Offending dot counter.
        dot: u16,
    },
    /// PPU mode value or `(LY, mode)` combination is invalid.
    InvalidMode {
        /// Offending mode byte.
        mode: u8,
    },
    /// Fine `SCX & 7` value exceeds `7`.
    InvalidFineScroll {
        /// Offending fine scroll.
        scx_fine: u8,
    },
    /// Scanline sprite count exceeds `MAX_SPRITES_PER_SCANLINE` (`10`).
    TooManySprites {
        /// Offending sprite count.
        count: u8,
    },
    /// Address is outside the valid PPU MMIO, VRAM, or OAM region.
    AddressOutOfBounds {
        /// Offending 16-bit address or offset.
        addr: u16,
    },
    /// Caller buffer is smaller than required.
    BufferTooSmall {
        /// Required buffer length in bytes.
        required: usize,
        /// Provided buffer length in bytes.
        actual: usize,
    },
    /// Target `PixelContainer` dimensions do not match `160x144`.
    ContainerDimensionsMismatch {
        /// Provided width.
        width: u32,
        /// Provided height.
        height: u32,
    },
    /// Palette bit depth or color count is incompatible with DMG `Bpp2`.
    InvalidPalette,
    /// A shade index exceeds the 2-bit DMG range (`0..=3`).
    InvalidPaletteShade {
        /// Offending shade index.
        shade: u8,
    },
    /// Coordinate `(x, y)` lies outside `160x144`.
    PixelOutOfBounds {
        /// X coordinate.
        x: u16,
        /// Y coordinate.
        y: u16,
    },
    /// Underlying Z80 CPU simulator halted or rejected an opcode.
    CpuExecutionFailed,
}

impl std::fmt::Display for GameBoyPpuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StepBudgetExceeded { requested, limit } => {
                write!(f, "step budget {requested} exceeds limit {limit}")
            }
            Self::InvalidScanline { ly } => write!(f, "invalid scanline LY={ly}"),
            Self::InvalidDot { dot } => write!(f, "invalid scanline dot={dot}"),
            Self::InvalidMode { mode } => write!(f, "invalid PPU mode={mode}"),
            Self::InvalidFineScroll { scx_fine } => {
                write!(f, "invalid fine scroll {scx_fine}")
            }
            Self::TooManySprites { count } => {
                write!(f, "sprite count {count} exceeds scanline limit 10")
            }
            Self::AddressOutOfBounds { addr } => {
                write!(f, "address 0x{addr:04X} out of PPU bounds")
            }
            Self::BufferTooSmall { required, actual } => {
                write!(f, "buffer too small: need {required}, have {actual}")
            }
            Self::ContainerDimensionsMismatch { width, height } => {
                write!(
                    f,
                    "pixel container dimensions {width}x{height} do not match 160x144"
                )
            }
            Self::InvalidPalette => write!(f, "invalid DMG 2bpp palette"),
            Self::InvalidPaletteShade { shade } => {
                write!(f, "DMG palette shade {shade} exceeds 3")
            }
            Self::PixelOutOfBounds { x, y } => write!(f, "pixel ({x}, {y}) out of 160x144"),
            Self::CpuExecutionFailed => write!(f, "Z80 CPU execution failed"),
        }
    }
}

impl std::error::Error for GameBoyPpuError {}

/// DMG PPU hardware mode (`STAT` bits `1..=0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PpuMode {
    /// Mode 0: Horizontal blanking (VRAM and OAM accessible).
    HBlank = 0,
    /// Mode 1: Vertical blanking on scanlines `144..=153` (VRAM and OAM accessible).
    VBlank = 1,
    /// Mode 2: OAM Search during dots `0..80` of visible scanlines (OAM locked).
    OamSearch = 2,
    /// Mode 3: Pixel Transfer during dots `80..80+mode3_dots` (VRAM and OAM locked).
    PixelTransfer = 3,
}

impl PpuMode {
    /// Convert a numeric mode (`0..=3`) to [`PpuMode`].
    pub fn from_u8(val: u8) -> Result<Self, GameBoyPpuError> {
        match val {
            0 => Ok(Self::HBlank),
            1 => Ok(Self::VBlank),
            2 => Ok(Self::OamSearch),
            3 => Ok(Self::PixelTransfer),
            _ => Err(GameBoyPpuError::InvalidMode { mode: val }),
        }
    }

    /// Numeric `STAT` bits `1..=0` representation.
    pub const fn as_u8(self) -> u8 {
        self as u8
    }
}

/// Summary returned by [`GameBoyPpu::ppu_step_cycles`] and [`GameBoyPpu::ppu_step_frame`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PpuStepOutcome {
    /// Number of T-cycles advanced in this call.
    pub cycles_advanced: u64,
    /// Number of complete frames finished during this call.
    pub frames_completed: u32,
    /// True if VBlank (`LY == 144`) was entered during this call.
    pub vblank_triggered: bool,
    /// True if a rising edge occurred on the `STAT` IRQ line during this call.
    pub stat_triggered: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct OamEntry {
    y_pos: u8,
    x_pos: u8,
    tile_index: u8,
    flags: u8,
    oam_index: u8,
}

impl OamEntry {
    const fn use_obp1(self) -> bool {
        (self.flags & 0x10) != 0
    }

    const fn x_flip(self) -> bool {
        (self.flags & 0x20) != 0
    }

    const fn y_flip(self) -> bool {
        (self.flags & 0x40) != 0
    }

    const fn bg_priority(self) -> bool {
        (self.flags & 0x80) != 0
    }
}

/// Pure, explicit-state Game Boy (LR35902 / DMG) Pixel Processing Unit.
///
/// The 8 KiB VRAM and `160x144` shade framebuffer are heap-boxed once in
/// [`GameBoyPpu::new_ppu`] so `size_of::<GameBoyPpu>()` stays well below 8 KiB
/// (preventing stack overflows in debug builds) and [`GameBoyPpu::ppu_hard_reset`]
/// resets all memory and state in place with zero heap allocations.
#[derive(Debug, Clone)]
pub struct GameBoyPpu {
    vram: Box<[u8]>,
    frame_shades: Box<[u8]>,
    oam: [u8; OAM_SIZE],
    scanline_sprites: [OamEntry; MAX_SPRITES_PER_SCANLINE],
    scanline_sprite_count: u8,
    oam_overflow: bool,

    lcdc: u8,
    stat_enable: u8,
    scy: u8,
    scx: u8,
    ly: u8,
    lyc: u8,
    dma: u8,
    bgp: u8,
    obp0: u8,
    obp1: u8,
    wy: u8,
    wx: u8,

    dot: u16,
    mode: PpuMode,
    current_mode3_dots: u16,
    window_line_counter: u8,
    stat_irq_line: bool,
    vblank_irq_pending: bool,
    stat_irq_pending: bool,
    dma_cycles_remaining: u16,
    cycles_executed: u64,
    frames_completed: u64,
}

impl GameBoyPpu {
    /// Allocate a fresh DMG PPU with boxed 8 KiB VRAM and `160x144` framebuffer.
    pub fn new_ppu() -> Self {
        let mut ppu = Self {
            vram: vec![0u8; VRAM_SIZE].into_boxed_slice(),
            frame_shades: vec![0u8; FRAME_PIXEL_COUNT].into_boxed_slice(),
            oam: [0u8; OAM_SIZE],
            scanline_sprites: [OamEntry::default(); MAX_SPRITES_PER_SCANLINE],
            scanline_sprite_count: 0,
            oam_overflow: false,
            lcdc: 0x91,
            stat_enable: 0,
            scy: 0,
            scx: 0,
            ly: 0,
            lyc: 0,
            dma: 0,
            bgp: 0xE4,
            obp0: 0xE4,
            obp1: 0xE4,
            wy: 0,
            wx: 0,
            dot: 0,
            mode: PpuMode::OamSearch,
            current_mode3_dots: MODE3_BASE_DOTS,
            window_line_counter: 0,
            stat_irq_line: false,
            vblank_irq_pending: false,
            stat_irq_pending: false,
            dma_cycles_remaining: 0,
            cycles_executed: 0,
            frames_completed: 0,
        };
        ppu.refresh_scanline_setup();
        ppu
    }

    /// Reset all PPU buffers and registers in place with **zero heap allocations**.
    pub fn ppu_hard_reset(&mut self) {
        self.vram.fill(0);
        self.frame_shades.fill(0);
        self.oam.fill(0);
        self.scanline_sprites.fill(OamEntry::default());
        self.scanline_sprite_count = 0;
        self.oam_overflow = false;

        self.lcdc = 0x91;
        self.stat_enable = 0;
        self.scy = 0;
        self.scx = 0;
        self.ly = 0;
        self.lyc = 0;
        self.dma = 0;
        self.bgp = 0xE4;
        self.obp0 = 0xE4;
        self.obp1 = 0xE4;
        self.wy = 0;
        self.wx = 0;

        self.dot = 0;
        self.mode = PpuMode::OamSearch;
        self.current_mode3_dots = MODE3_BASE_DOTS;
        self.window_line_counter = 0;
        self.stat_irq_line = false;
        self.vblank_irq_pending = false;
        self.stat_irq_pending = false;
        self.dma_cycles_remaining = 0;
        self.cycles_executed = 0;
        self.frames_completed = 0;
        self.refresh_scanline_setup();
    }

    /// True when `LCDC.7` (LCD display enable) is set.
    pub const fn lcd_enabled(&self) -> bool {
        (self.lcdc & 0x80) != 0
    }

    /// True when `LCDC.5` (Window display enable) is set.
    pub const fn window_enabled(&self) -> bool {
        (self.lcdc & 0x20) != 0
    }

    /// True when `LCDC.1` (OBJ / sprite enable) is set.
    pub const fn obj_enabled(&self) -> bool {
        (self.lcdc & 0x02) != 0
    }

    /// True when `LCDC.0` (BG & Window enable on DMG) is set.
    pub const fn bg_enabled(&self) -> bool {
        (self.lcdc & 0x01) != 0
    }

    /// Current scanline `LY` (`0..=153`).
    pub const fn current_ly(&self) -> u8 {
        self.ly
    }

    /// Current dot within the scanline (`0..=455`).
    pub const fn current_dot(&self) -> u16 {
        self.dot
    }

    /// Current PPU hardware mode.
    pub const fn current_mode(&self) -> PpuMode {
        self.mode
    }

    /// Current Mode 3 duration in T-cycles for the active scanline.
    pub const fn current_mode3_duration(&self) -> u16 {
        self.current_mode3_dots
    }

    /// Current internal Window line counter (`0..=144`).
    pub const fn current_window_line_counter(&self) -> u8 {
        self.window_line_counter
    }

    /// Number of sprites selected for the current scanline (`0..=10`).
    pub const fn current_scanline_sprite_count(&self) -> u8 {
        self.scanline_sprite_count
    }

    /// True if more than 10 sprites matched on the current scanline.
    pub const fn scanline_oam_overflow(&self) -> bool {
        self.oam_overflow
    }

    /// Current logical-OR `STAT` interrupt line state (used for edge detection).
    pub const fn stat_irq_line_active(&self) -> bool {
        self.stat_irq_line
    }

    /// True if a VBlank interrupt edge is latched and unconsumed.
    pub const fn vblank_irq_pending(&self) -> bool {
        self.vblank_irq_pending
    }

    /// True if a STAT interrupt edge is latched and unconsumed.
    pub const fn stat_irq_pending(&self) -> bool {
        self.stat_irq_pending
    }

    /// Clear and return the VBlank pending latch.
    pub fn take_vblank_irq(&mut self) -> bool {
        let pending = self.vblank_irq_pending;
        self.vblank_irq_pending = false;
        pending
    }

    /// Clear and return the STAT pending latch.
    pub fn take_stat_irq(&mut self) -> bool {
        let pending = self.stat_irq_pending;
        self.stat_irq_pending = false;
        pending
    }

    /// Total T-cycles executed since creation or last hard reset.
    pub const fn total_cycles_executed(&self) -> u64 {
        self.cycles_executed
    }

    /// Total completed frames since creation or last hard reset.
    pub const fn total_frames_completed(&self) -> u64 {
        self.frames_completed
    }

    /// Remaining T-cycles in an active `$FF46` OAM DMA transfer (`0` when idle).
    pub const fn dma_cycles_remaining(&self) -> u16 {
        self.dma_cycles_remaining
    }

    /// Read the rendered `160x144` DMG shade slice (`0..=3` per pixel).
    pub fn frame_shades_slice(&self) -> &[u8] {
        &self.frame_shades
    }

    /// Read the rendered shade at pixel `(x, y)`.
    pub fn shade_at(&self, x: u16, y: u16) -> Result<u8, GameBoyPpuError> {
        if x >= LCD_WIDTH || y >= LCD_HEIGHT {
            return Err(GameBoyPpuError::PixelOutOfBounds { x, y });
        }
        let idx = usize::from(y) * usize::from(LCD_WIDTH) + usize::from(x);
        self.frame_shades
            .get(idx)
            .copied()
            .ok_or(GameBoyPpuError::PixelOutOfBounds { x, y })
    }

    /// Read a byte directly from 8 KiB VRAM (`offset` in `0..8192`), bypassing mode locks.
    pub fn ppu_read_vram_direct(&self, offset: u16) -> Result<u8, GameBoyPpuError> {
        self.vram
            .get(usize::from(offset))
            .copied()
            .ok_or(GameBoyPpuError::AddressOutOfBounds { addr: offset })
    }

    /// Write a byte directly into 8 KiB VRAM (`offset` in `0..8192`), bypassing mode locks.
    pub fn ppu_write_vram_direct(&mut self, offset: u16, value: u8) -> Result<(), GameBoyPpuError> {
        let slot = self
            .vram
            .get_mut(usize::from(offset))
            .ok_or(GameBoyPpuError::AddressOutOfBounds { addr: offset })?;
        *slot = value;
        Ok(())
    }

    /// Copy a slice into 8 KiB VRAM starting at `offset`, atomically checking bounds first.
    pub fn ppu_load_vram_slice(&mut self, offset: u16, data: &[u8]) -> Result<(), GameBoyPpuError> {
        let start = usize::from(offset);
        let end = start
            .checked_add(data.len())
            .ok_or(GameBoyPpuError::AddressOutOfBounds { addr: offset })?;
        let target = self
            .vram
            .get_mut(start..end)
            .ok_or(GameBoyPpuError::AddressOutOfBounds { addr: offset })?;
        target.copy_from_slice(data);
        Ok(())
    }

    /// Read a byte directly from 160-byte OAM (`offset` in `0..160`), bypassing mode locks.
    pub fn ppu_read_oam_direct(&self, offset: u16) -> Result<u8, GameBoyPpuError> {
        self.oam
            .get(usize::from(offset))
            .copied()
            .ok_or(GameBoyPpuError::AddressOutOfBounds { addr: offset })
    }

    /// Write a byte directly into 160-byte OAM (`offset` in `0..160`), bypassing mode locks.
    pub fn ppu_write_oam_direct(&mut self, offset: u16, value: u8) -> Result<(), GameBoyPpuError> {
        let slot = self
            .oam
            .get_mut(usize::from(offset))
            .ok_or(GameBoyPpuError::AddressOutOfBounds { addr: offset })?;
        *slot = value;
        Ok(())
    }

    /// Execute an `$FF46` OAM DMA transfer of 160 bytes from `source_160` into OAM.
    ///
    /// Atomically validates `source_160.len() >= OAM_SIZE` before mutating OAM or `DMA`.
    pub fn ppu_oam_dma(&mut self, page: u8, source_160: &[u8]) -> Result<(), GameBoyPpuError> {
        if source_160.len() < OAM_SIZE {
            return Err(GameBoyPpuError::BufferTooSmall {
                required: OAM_SIZE,
                actual: source_160.len(),
            });
        }
        self.oam.copy_from_slice(&source_160[..OAM_SIZE]);
        self.dma = page;
        self.dma_cycles_remaining = DMA_TRANSFER_CYCLES;
        if self.lcd_enabled() && self.dot == 0 && self.ly < SCANLINES_VISIBLE {
            self.refresh_scanline_setup();
        }
        Ok(())
    }

    /// Read a DMG PPU MMIO register (`$FF40..=$FF4B`).
    pub fn ppu_mmio_read(&self, addr: u16) -> Result<u8, GameBoyPpuError> {
        if !(MMIO_START..=MMIO_END).contains(&addr) {
            return Err(GameBoyPpuError::AddressOutOfBounds { addr });
        }
        let val = match addr {
            0xFF40 => self.lcdc,
            0xFF41 => {
                let coincidence = if self.ly == self.lyc { 0x04 } else { 0x00 };
                let mode_bits = if self.lcd_enabled() {
                    self.mode.as_u8()
                } else {
                    0
                };
                0x80 | (self.stat_enable & 0x78) | coincidence | mode_bits
            }
            0xFF42 => self.scy,
            0xFF43 => self.scx,
            0xFF44 => self.ly,
            0xFF45 => self.lyc,
            0xFF46 => self.dma,
            0xFF47 => self.bgp,
            0xFF48 => self.obp0,
            0xFF49 => self.obp1,
            0xFF4A => self.wy,
            0xFF4B => self.wx,
            _ => return Err(GameBoyPpuError::AddressOutOfBounds { addr }),
        };
        Ok(val)
    }

    /// Write a DMG PPU MMIO register (`$FF40..=$FF4B`).
    ///
    /// Note: `$FF44` (`LY`) is read-only on DMG so writes are ignored; `$FF46` (`DMA`)
    /// latches the source page (use [`GameBoyPpu::ppu_oam_dma`] or `bridge_cpu` to
    /// supply the 160 source bytes).
    pub fn ppu_mmio_write(&mut self, addr: u16, value: u8) -> Result<(), GameBoyPpuError> {
        if !(MMIO_START..=MMIO_END).contains(&addr) {
            return Err(GameBoyPpuError::AddressOutOfBounds { addr });
        }
        match addr {
            0xFF40 => {
                let was_on = self.lcd_enabled();
                self.lcdc = value;
                let now_on = self.lcd_enabled();
                if was_on && !now_on {
                    self.ly = 0;
                    self.dot = 0;
                    self.mode = PpuMode::HBlank;
                    self.window_line_counter = 0;
                    self.scanline_sprite_count = 0;
                    self.oam_overflow = false;
                    self.stat_irq_line = false;
                    self.frame_shades.fill(0);
                } else if !was_on && now_on {
                    self.ly = 0;
                    self.dot = 0;
                    self.mode = PpuMode::OamSearch;
                    self.window_line_counter = 0;
                    self.refresh_scanline_setup();
                    self.update_stat_irq_line();
                } else if now_on && self.dot <= OAM_SEARCH_DOTS && self.ly < SCANLINES_VISIBLE {
                    self.refresh_scanline_setup();
                }
            }
            0xFF41 => {
                self.stat_enable = value & 0x78;
                self.update_stat_irq_line();
            }
            0xFF42 => self.scy = value,
            0xFF43 => {
                self.scx = value;
                if self.lcd_enabled() && self.dot < OAM_SEARCH_DOTS && self.ly < SCANLINES_VISIBLE {
                    let win_active = self.window_active_on_current_line();
                    if let Ok(m3) =
                        compute_mode3_dots(self.scx & 7, self.scanline_sprite_count, win_active)
                    {
                        self.current_mode3_dots = m3;
                    }
                }
            }
            0xFF44 => {
                // LY is read-only on DMG hardware.
            }
            0xFF45 => {
                self.lyc = value;
                self.update_stat_irq_line();
            }
            0xFF46 => {
                self.dma = value;
            }
            0xFF47 => self.bgp = value,
            0xFF48 => self.obp0 = value,
            0xFF49 => self.obp1 = value,
            0xFF4A => self.wy = value,
            0xFF4B => self.wx = value,
            _ => return Err(GameBoyPpuError::AddressOutOfBounds { addr }),
        }
        Ok(())
    }

    /// CPU-bus read across VRAM (`$8000..=$9FFF`), OAM (`$FE00..=$FE9F`), and MMIO
    /// (`$FF40..=$FF4B`), enforcing DMG PPU mode-locking (`0xFF` when locked).
    pub fn ppu_cpu_read(&self, addr: u16) -> Result<u8, GameBoyPpuError> {
        if (VRAM_START..=VRAM_END).contains(&addr) {
            if self.lcd_enabled() && self.mode == PpuMode::PixelTransfer {
                return Ok(0xFF);
            }
            return self.ppu_read_vram_direct(addr - VRAM_START);
        }
        if (OAM_START..=OAM_END).contains(&addr) {
            if self.lcd_enabled()
                && matches!(self.mode, PpuMode::OamSearch | PpuMode::PixelTransfer)
            {
                return Ok(0xFF);
            }
            return self.ppu_read_oam_direct(addr - OAM_START);
        }
        if (MMIO_START..=MMIO_END).contains(&addr) {
            return self.ppu_mmio_read(addr);
        }
        Err(GameBoyPpuError::AddressOutOfBounds { addr })
    }

    /// CPU-bus write across VRAM (`$8000..=$9FFF`), OAM (`$FE00..=$FE9F`), and MMIO
    /// (`$FF40..=$FF4B`), enforcing DMG PPU mode-locking (writes ignored when locked).
    pub fn ppu_cpu_write(&mut self, addr: u16, value: u8) -> Result<(), GameBoyPpuError> {
        if (VRAM_START..=VRAM_END).contains(&addr) {
            if self.lcd_enabled() && self.mode == PpuMode::PixelTransfer {
                return Ok(());
            }
            return self.ppu_write_vram_direct(addr - VRAM_START, value);
        }
        if (OAM_START..=OAM_END).contains(&addr) {
            if self.lcd_enabled()
                && matches!(self.mode, PpuMode::OamSearch | PpuMode::PixelTransfer)
            {
                return Ok(());
            }
            return self.ppu_write_oam_direct(addr - OAM_START, value);
        }
        if (MMIO_START..=MMIO_END).contains(&addr) {
            return self.ppu_mmio_write(addr, value);
        }
        Err(GameBoyPpuError::AddressOutOfBounds { addr })
    }

    /// Step the PPU forward by `cycles` T-cycles (up to `MAX_STEP_CYCLES`).
    ///
    /// Atomically validates `cycles` and internal timing invariants before mutating state.
    pub fn ppu_step_cycles(&mut self, cycles: u64) -> Result<PpuStepOutcome, GameBoyPpuError> {
        validate_step_budget(cycles)?;
        if self.lcd_enabled() {
            validate_ppu_timing(self.ly, self.dot, self.mode.as_u8())?;
        }

        let mut outcome = PpuStepOutcome {
            cycles_advanced: cycles,
            ..PpuStepOutcome::default()
        };

        if cycles == 0 {
            return Ok(outcome);
        }

        if self.dma_cycles_remaining > 0 {
            let dec = cycles.min(u64::from(self.dma_cycles_remaining)) as u16;
            self.dma_cycles_remaining = self.dma_cycles_remaining.saturating_sub(dec);
        }

        self.cycles_executed = self.cycles_executed.saturating_add(cycles);

        if !self.lcd_enabled() {
            return Ok(outcome);
        }

        for _ in 0..cycles {
            self.step_one_t_cycle(&mut outcome)?;
        }

        Ok(outcome)
    }

    /// Step the PPU by exactly one DMG frame (`70,224` T-cycles).
    pub fn ppu_step_frame(&mut self) -> Result<PpuStepOutcome, GameBoyPpuError> {
        self.ppu_step_cycles(u64::from(CYCLES_PER_FRAME))
    }

    /// Blit the `160x144` DMG shade framebuffer into a caller-owned [`PixelContainer`]
    /// using a built-in [`DmgPalettePreset`] and zero heap allocations.
    pub fn ppu_blit_to_container(
        &self,
        preset: DmgPalettePreset,
        dst: &mut PixelContainer,
    ) -> Result<usize, GameBoyPpuError> {
        let palette = preset.build_palette()?;
        blit_dmg_shades_to_container(&self.frame_shades, &palette, dst)
    }

    /// Blit the `160x144` DMG shade framebuffer into a caller-owned [`PixelContainer`]
    /// using a caller-supplied `BitDepth::Bpp2` [`Palette`] and zero heap allocations.
    pub fn ppu_blit_with_palette(
        &self,
        palette: &Palette,
        dst: &mut PixelContainer,
    ) -> Result<usize, GameBoyPpuError> {
        blit_dmg_shades_to_container(&self.frame_shades, palette, dst)
    }

    fn window_active_on_current_line(&self) -> bool {
        window_triggers_on_line(
            self.lcd_enabled(),
            self.window_enabled(),
            self.ly,
            self.wy,
            self.wx,
        )
        .unwrap_or(false)
    }

    fn refresh_scanline_setup(&mut self) {
        if !self.lcd_enabled() || self.ly >= SCANLINES_VISIBLE {
            self.scanline_sprite_count = 0;
            self.oam_overflow = false;
            return;
        }
        let sprite_height: i16 = if (self.lcdc & 0x04) != 0 { 16 } else { 8 };
        let line = i16::from(self.ly);
        let mut count: usize = 0;
        let mut overflow = false;

        for idx in 0..OAM_SPRITE_COUNT {
            let base = idx * 4;
            let y_pos = self.oam[base];
            let x_pos = self.oam[base + 1];
            let tile_index = self.oam[base + 2];
            let flags = self.oam[base + 3];
            let top = i16::from(y_pos) - 16;
            if line >= top && line < top + sprite_height {
                if count < MAX_SPRITES_PER_SCANLINE {
                    self.scanline_sprites[count] = OamEntry {
                        y_pos,
                        x_pos,
                        tile_index,
                        flags,
                        oam_index: idx as u8,
                    };
                    count += 1;
                } else {
                    overflow = true;
                    break;
                }
            }
        }
        self.scanline_sprite_count = count as u8;
        self.oam_overflow = overflow;
        let win_active = self.window_active_on_current_line();
        if let Ok(m3) = compute_mode3_dots(self.scx & 7, self.scanline_sprite_count, win_active) {
            self.current_mode3_dots = m3;
        } else {
            self.current_mode3_dots = MODE3_BASE_DOTS;
        }
    }

    fn update_stat_irq_line(&mut self) -> bool {
        if !self.lcd_enabled() {
            self.stat_irq_line = false;
            return false;
        }
        let coincidence = self.ly == self.lyc;
        let cond_lyc = (self.stat_enable & 0x40) != 0 && coincidence;
        let cond_m2 = (self.stat_enable & 0x20) != 0 && self.mode == PpuMode::OamSearch;
        let cond_m1 = (self.stat_enable & 0x10) != 0 && self.mode == PpuMode::VBlank;
        let cond_m0 = (self.stat_enable & 0x08) != 0 && self.mode == PpuMode::HBlank;
        let line = cond_lyc || cond_m2 || cond_m1 || cond_m0;
        let rising = line && !self.stat_irq_line;
        if rising {
            self.stat_irq_pending = true;
        }
        self.stat_irq_line = line;
        rising
    }

    fn step_one_t_cycle(&mut self, outcome: &mut PpuStepOutcome) -> Result<(), GameBoyPpuError> {
        if self.dot == 0 && self.ly < SCANLINES_VISIBLE {
            self.refresh_scanline_setup();
            if self.update_stat_irq_line() {
                outcome.stat_triggered = true;
            }
        }

        self.dot += 1;

        if self.ly < SCANLINES_VISIBLE {
            let mode3_end = OAM_SEARCH_DOTS + self.current_mode3_dots;
            if self.dot == OAM_SEARCH_DOTS {
                self.mode = PpuMode::PixelTransfer;
                if self.update_stat_irq_line() {
                    outcome.stat_triggered = true;
                }
            } else if self.dot == mode3_end {
                self.mode = PpuMode::HBlank;
                self.render_visible_scanline();
                if self.window_active_on_current_line() {
                    self.window_line_counter = self.window_line_counter.saturating_add(1);
                }
                if self.update_stat_irq_line() {
                    outcome.stat_triggered = true;
                }
            }
        }

        if self.dot >= DOTS_PER_SCANLINE {
            self.dot = 0;
            let next_ly = advance_scanline_ly(self.ly)?;
            self.ly = next_ly;

            if self.ly == SCANLINES_VISIBLE {
                self.mode = PpuMode::VBlank;
                self.vblank_irq_pending = true;
                self.frames_completed = self.frames_completed.saturating_add(1);
                outcome.frames_completed = outcome.frames_completed.saturating_add(1);
                outcome.vblank_triggered = true;
                if self.update_stat_irq_line() {
                    outcome.stat_triggered = true;
                }
            } else if self.ly < SCANLINES_VISIBLE {
                if self.ly == 0 {
                    self.window_line_counter = 0;
                }
                self.mode = PpuMode::OamSearch;
                self.refresh_scanline_setup();
                if self.update_stat_irq_line() {
                    outcome.stat_triggered = true;
                }
            } else {
                self.mode = PpuMode::VBlank;
                if self.update_stat_irq_line() {
                    outcome.stat_triggered = true;
                }
            }
        }

        Ok(())
    }

    fn decode_tile_color(&self, tile_index: u8, unsigned_area: bool, row: u8, col: u8) -> u8 {
        let base_offset: usize = if unsigned_area {
            usize::from(tile_index) * 16
        } else {
            let signed_id = (tile_index as i8) as isize;
            (0x1000isize + signed_id * 16) as usize
        };
        let byte_offset = base_offset + usize::from(row & 7) * 2;
        let lo = self.vram.get(byte_offset).copied().unwrap_or(0);
        let hi = self.vram.get(byte_offset + 1).copied().unwrap_or(0);
        let bit = 7 - (col & 7);
        (((hi >> bit) & 1) << 1) | ((lo >> bit) & 1)
    }

    fn decode_sprite_color(&self, spr: OamEntry, line_in_sprite: u8, col_in_sprite: u8) -> u8 {
        let tall = (self.lcdc & 0x04) != 0;
        let height: u8 = if tall { 16 } else { 8 };
        let y = if spr.y_flip() {
            height.saturating_sub(1).saturating_sub(line_in_sprite)
        } else {
            line_in_sprite
        };
        let x = if spr.x_flip() {
            7u8.saturating_sub(col_in_sprite)
        } else {
            col_in_sprite
        };
        let tile = if tall {
            if y < 8 {
                spr.tile_index & 0xFE
            } else {
                (spr.tile_index & 0xFE) | 0x01
            }
        } else {
            spr.tile_index
        };
        let base_offset = usize::from(tile) * 16 + usize::from(y & 7) * 2;
        let lo = self.vram.get(base_offset).copied().unwrap_or(0);
        let hi = self.vram.get(base_offset + 1).copied().unwrap_or(0);
        let bit = 7 - (x & 7);
        (((hi >> bit) & 1) << 1) | ((lo >> bit) & 1)
    }

    fn render_visible_scanline(&mut self) {
        let ly = self.ly;
        if ly >= SCANLINES_VISIBLE {
            return;
        }
        let row_start = usize::from(ly) * usize::from(LCD_WIDTH);
        let bg_on = self.bg_enabled();
        let win_active = self.window_active_on_current_line();
        let win_start_x = i16::from(self.wx) - 7;
        let unsigned_tiles = (self.lcdc & 0x10) != 0;
        let bg_map_base: usize = if (self.lcdc & 0x08) != 0 {
            0x1C00
        } else {
            0x1800
        };
        let win_map_base: usize = if (self.lcdc & 0x40) != 0 {
            0x1C00
        } else {
            0x1800
        };
        let obj_on = self.obj_enabled();
        let spr_count = usize::from(self.scanline_sprite_count).min(MAX_SPRITES_PER_SCANLINE);

        for x in 0..LCD_WIDTH {
            let ix = x as i16;
            let bg_color_id = if !bg_on {
                0u8
            } else if win_active && ix >= win_start_x {
                let win_x = (ix - win_start_x) as u8;
                let win_y = self.window_line_counter;
                let tx = usize::from(win_x >> 3);
                let ty = usize::from(win_y >> 3);
                let tile_id = self
                    .vram
                    .get(win_map_base + ty * 32 + tx)
                    .copied()
                    .unwrap_or(0);
                self.decode_tile_color(tile_id, unsigned_tiles, win_y & 7, win_x & 7)
            } else {
                let bg_x = (x as u8).wrapping_add(self.scx);
                let bg_y = ly.wrapping_add(self.scy);
                let tx = usize::from(bg_x >> 3);
                let ty = usize::from(bg_y >> 3);
                let tile_id = self
                    .vram
                    .get(bg_map_base + ty * 32 + tx)
                    .copied()
                    .unwrap_or(0);
                self.decode_tile_color(tile_id, unsigned_tiles, bg_y & 7, bg_x & 7)
            };

            let mut final_shade = if bg_on {
                map_dmg_palette(self.bgp, bg_color_id)
            } else {
                0
            };

            if obj_on {
                let mut best_x: Option<u8> = None;
                let mut best_spr: Option<(u8, OamEntry)> = None;

                for idx in 0..spr_count {
                    let spr = self.scanline_sprites[idx];
                    let sx = i16::from(spr.x_pos) - 8;
                    if ix < sx || ix >= sx + 8 {
                        continue;
                    }
                    let sy = i16::from(spr.y_pos) - 16;
                    let line_in_sprite = (i16::from(ly) - sy) as u8;
                    let col_in_sprite = (ix - sx) as u8;
                    let spr_color = self.decode_sprite_color(spr, line_in_sprite, col_in_sprite);
                    if spr_color == 0 {
                        continue;
                    }
                    if best_x.is_none_or(|bx| spr.x_pos < bx) {
                        best_x = Some(spr.x_pos);
                        best_spr = Some((spr_color, spr));
                    }
                }

                if let Some((spr_color, spr)) = best_spr {
                    let hidden_by_bg = spr.bg_priority() && bg_color_id != 0;
                    if !hidden_by_bg {
                        let reg = if spr.use_obp1() { self.obp1 } else { self.obp0 };
                        final_shade = map_dmg_palette(reg, spr_color);
                    }
                }
            }

            if let Some(dst) = self.frame_shades.get_mut(row_start + usize::from(x)) {
                *dst = final_shade;
            }
        }
    }
}

/// Map a 2-bit DMG color ID (`0..=3`) through `BGP`/`OBP0`/`OBP1` to a 2-bit shade (`0..=3`).
#[inline]
pub const fn map_dmg_palette(palette_reg: u8, color_id: u8) -> u8 {
    (palette_reg >> ((color_id & 3) * 2)) & 3
}
