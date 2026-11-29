//! # Ricoh 2C02 Cycle-Accurate PPU Core (`VER04m` `state=explicit`)
//!
//! Implements the NTSC Ricoh 2C02 Picture Processing Unit used in the
//! Nintendo Entertainment System (NES / Famicom):
//!
//! - **Frame Geometry:** 262 scanlines (`0..=239` visible, `240` post-render,
//!   `241..=260` VBlank, `261` pre-render), 341 dots per scanline (`0..=340`),
//!   and the hardware odd-frame cycle skip (scanline `261`, dot `339 -> 0`
//!   when rendering is enabled).
//! - **Loopy Scrolling (`v`, `t`, `fine_x`, `w`):** Exact 15-bit VRAM address
//!   register mechanics across `$2000`/`$2002`/`$2005`/`$2006`/`$2007`, coarse-X
//!   and fine-Y increments, dot `257` horizontal `t -> v` reload, and
//!   pre-render dots `280..=304` vertical `t -> v` reload.
//! - **VBlank & Edge-Triggered NMI:** `PPUSTATUS.vblank` asserted at scanline
//!   `241` dot `1`, cleared along with `sprite_0_hit` and `sprite_overflow` at
//!   scanline `261` dot `1`, `$2002` dot `0`/`1` race suppression, and NMI edge
//!   detection on `false -> true` transitions of `nmi_enable && vblank`.
//! - **64-Sprite OAM & Pixel-Accurate Sprite 0 Hit:** 256-byte primary OAM
//!   (Y byte stores `screen_y - 1` per hardware), 32-byte secondary OAM
//!   (8-sprite scanline cap + `SPRITE_OVERFLOW`), `8x8` and `8x16` sprite modes,
//!   H/V flipping, BG/FG priority, and left-8px-clip-aware Sprite 0 hit.
//! - **Zero-Allocation Hot Path (`VER07`):** All buffers live inside `Ppu2C02`
//!   or are caller-owned (`PixelContainer`, `&mut [u8]`).

use core::fmt;

use palette_indexed::{blit_indexed_to_container, BitDepth, IndexedImage, BLIT_OPAQUE};
use pixel_container::PixelContainer;

use crate::chr::ChrBus;
use crate::palette::{
    apply_color_emphasis, build_master_palette, mask_palette_address, PALETTE_RAM_LEN,
};

/// Visible frame width in pixels.
pub const SCREEN_WIDTH: usize = 256;

/// Visible frame height in pixels.
pub const SCREEN_HEIGHT: usize = 240;

/// Total visible pixels per frame (`256 * 240 = 61_440`).
pub const FRAME_PIXEL_COUNT: usize = SCREEN_WIDTH * SCREEN_HEIGHT;

/// Total RGBA8 bytes per frame (`256 * 240 * 4 = 245_760`, 240 KiB).
pub const FRAME_RGBA_BYTES: usize = FRAME_PIXEL_COUNT * 4;

/// Total NTSC scanlines per frame (`0..=261`).
pub const SCANLINES_PER_FRAME: u16 = 262;

/// Total PPU dots per scanline (`0..=340`).
pub const DOTS_PER_SCANLINE: u16 = 341;

/// Scanline where VBlank flag is raised (dot 1).
pub const VBLANK_SCANLINE: u16 = 241;

/// Pre-render scanline index (`261`).
pub const PRERENDER_SCANLINE: u16 = 261;

/// Size of the internal 2 KiB / 4 KiB nametable CIRAM buffer.
pub const CIRAM_BUFFER_BYTES: usize = 4096;

/// Size of primary OAM in bytes (64 sprites * 4 bytes).
pub const PRIMARY_OAM_BYTES: usize = 256;

/// Size of secondary OAM in bytes (8 sprites * 4 bytes).
pub const SECONDARY_OAM_BYTES: usize = 32;

/// Maximum PPU dots allowed in a single [`Ppu2C02::ppu_step_dots`] call
/// (CWE-400 / CWE-835 bounded execution guard).
pub const MAX_STEP_DOTS: u32 = 1_000_000;

/// Maximum CPU cycles allowed in a single [`Ppu2C02::ppu_step_cpu_cycles`] call
/// (`MAX_STEP_DOTS / 3`).
pub const MAX_STEP_CPU_CYCLES: u32 = MAX_STEP_DOTS / 3;

/// Number of PPU dots without bus refresh before open-bus dynamic latch decays
/// to zero (~36 NTSC frames).
pub const OPEN_BUS_DECAY_DOTS: u32 = 36 * (SCANLINES_PER_FRAME as u32) * (DOTS_PER_SCANLINE as u32);

/// Typed error surface for every fallible operation in `sim-nes-ppu`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PpuError {
    /// Requested dot or CPU cycle budget exceeded [`MAX_STEP_DOTS`] / [`MAX_STEP_CPU_CYCLES`].
    StepBudgetExceeded {
        /// Requested step count.
        requested: u32,
        /// Maximum permitted step count.
        max: u32,
    },
    /// Caller-supplied slice was smaller than required.
    BufferTooSmall {
        /// Minimum bytes required.
        required: usize,
        /// Bytes actually provided.
        actual: usize,
    },
    /// Target [`PixelContainer`] did not match `256 x 240`.
    InvalidDimensions {
        /// Actual container width.
        width: u32,
        /// Actual container height.
        height: u32,
    },
    /// Target [`PixelContainer`] backing `data.len()` did not equal `256 * 240 * 4`.
    ContainerMismatch {
        /// Expected byte length (`245_760`).
        expected_bytes: usize,
        /// Actual byte length.
        actual_bytes: usize,
    },
    /// Checked MMIO register address was outside `$2000`–`$3FFF`.
    InvalidRegisterAddress {
        /// Offending 16-bit CPU address.
        addr: u16,
    },
    /// Index or slice length exceeded its hardware bound.
    OutOfBounds {
        /// Offending index or length.
        index: usize,
        /// Exclusive upper limit.
        limit: usize,
    },
    /// Explicit timing state had `scanline >= 262` or `dot >= 341`.
    InvalidScanlineOrDot {
        /// Scanline field value.
        scanline: u16,
        /// Dot field value.
        dot: u16,
    },
    /// Internal or caller-supplied state failed invariant validation.
    CorruptedStateInvariant,
    /// MOS 6502 bridge encountered a halted CPU or bus error.
    CpuBridgeError {
        /// Static description of the failure.
        reason: &'static str,
    },
}

impl fmt::Display for PpuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StepBudgetExceeded { requested, max } => {
                write!(f, "step budget {requested} exceeds maximum {max}")
            }
            Self::BufferTooSmall { required, actual } => {
                write!(f, "buffer too small: need {required} bytes, got {actual}")
            }
            Self::InvalidDimensions { width, height } => {
                write!(
                    f,
                    "invalid container dimensions {width}x{height} (expected {SCREEN_WIDTH}x{SCREEN_HEIGHT})"
                )
            }
            Self::ContainerMismatch {
                expected_bytes,
                actual_bytes,
            } => {
                write!(
                    f,
                    "pixel container length {actual_bytes} does not match expected {expected_bytes}"
                )
            }
            Self::InvalidRegisterAddress { addr } => {
                write!(
                    f,
                    "address {addr:#06X} is outside PPU MMIO range $2000-$3FFF"
                )
            }
            Self::OutOfBounds { index, limit } => {
                write!(f, "index {index} out of bounds (limit {limit})")
            }
            Self::InvalidScanlineOrDot { scanline, dot } => {
                write!(f, "invalid PPU coordinate scanline={scanline}, dot={dot}")
            }
            Self::CorruptedStateInvariant => write!(f, "corrupted PPU state invariant"),
            Self::CpuBridgeError { reason } => write!(f, "6502 bridge error: {reason}"),
        }
    }
}

impl std::error::Error for PpuError {}

/// Nametable VRAM mirroring configuration (`$2000`–`$2FFF`).
///
/// ```text
/// Horizontal: [A][A]   Vertical: [A][B]   SingleLower: [A][A]   FourScreen: [A][B]
///             [B][B]             [A][B]                [A][A]               [C][D]
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MirroringMode {
    /// Horizontal mirroring (vertical arrangement): `$2000==$2400`, `$2800==$2C00`.
    Horizontal,
    /// Vertical mirroring (horizontal arrangement): `$2000==$2800`, `$2400==$2C00`.
    Vertical,
    /// All four nametable quadrants map to lower 1 KiB CIRAM page (`0x000..0x400`).
    SingleScreenLower,
    /// All four nametable quadrants map to upper 1 KiB CIRAM page (`0x400..0x800`).
    SingleScreenUpper,
    /// Cartridge provides an extra 2 KiB for 4 unique 1 KiB nametables (`0x000..0x1000`).
    FourScreen,
}

impl MirroringMode {
    /// Maps a PPU nametable address (`$2000`–`$3EFF`) to an offset inside the
    /// 4 KiB `ciram` backing array (`0..4096`).
    pub const fn nametable_ciram_index(self, addr: u16) -> usize {
        let offset = (addr & 0x0FFF) as usize;
        match self {
            Self::Horizontal => ((offset >> 1) & 0x0400) | (offset & 0x03FF),
            Self::Vertical => offset & 0x07FF,
            Self::SingleScreenLower => offset & 0x03FF,
            Self::SingleScreenUpper => 0x0400 | (offset & 0x03FF),
            Self::FourScreen => offset,
        }
    }
}

/// Explicit observable timing & status snapshot matching `sim-nes-ppu.warrant`
/// (`VER04m` `state=explicit`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PpuTimingSnapshot {
    /// Current scanline (`0..262`).
    pub scanline: u16,
    /// Current dot within scanline (`0..341`).
    pub dot: u16,
    /// Completed frames counter.
    pub frame_count: u64,
    /// Odd-frame toggle (triggers `339 -> 0` skip on scanline 261 when rendering).
    pub odd_frame: bool,
    /// True when either background or sprite rendering is enabled in `PPUMASK`.
    pub rendering_enabled: bool,
    /// Current `PPUSTATUS.vblank` flag.
    pub vblank: bool,
    /// Current `PPUCTRL.nmi_enable` flag.
    pub nmi_enable: bool,
    /// Current `PPUSTATUS.sprite_0_hit` flag.
    pub sprite_0_hit: bool,
    /// Current `PPUSTATUS.sprite_overflow` flag.
    pub sprite_overflow: bool,
}

/// Summary telemetry returned by [`Ppu2C02::ppu_step_dots`] and sibling steppers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepReport {
    /// Number of PPU dots advanced.
    pub dots_executed: u32,
    /// Total completed frames at the end of the step.
    pub frames_completed: u64,
    /// Number of NMI rising edges emitted during this step.
    pub nmi_edges: u32,
    /// Cumulative PPU A12 rising edges observed.
    pub a12_rising_edges: u64,
    /// `PPUSTATUS.sprite_0_hit` after stepping.
    pub sprite_0_hit: bool,
    /// `PPUSTATUS.sprite_overflow` after stepping.
    pub sprite_overflow: bool,
    /// `PPUSTATUS.vblank` after stepping.
    pub vblank: bool,
}

/// Latched sprite data prepared during dots `257..=320` for the next scanline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
struct ActiveSprite {
    x: u8,
    palette_and_prio: u8,
    pattern_lo: u8,
    pattern_hi: u8,
    is_sprite_0: bool,
}

/// Cycle-accurate Ricoh 2C02 NES Picture Processing Unit simulator.
///
/// Every byte of architectural state is held inline with **zero heap
/// allocation**. Rendering writes 6-bit NES master-palette indices (`0..=63`)
/// into an internal `256 x 240` indexed plane plus per-pixel `PPUMASK`
/// emphasis bits, then blits cleanly into caller-owned [`PixelContainer`]
/// buffers via [`palette_indexed`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ppu2C02 {
    // Registers
    ppuctrl: u8,
    ppumask: u8,
    vblank_flag: bool,
    sprite_0_hit: bool,
    sprite_overflow: bool,
    oam_addr: u8,

    // Loopy scrolling internal registers
    v: u16,
    t: u16,
    fine_x: u8,
    write_latch: bool,

    // MMIO read buffer & open-bus latch
    ppudata_read_buffer: u8,
    open_bus: u8,
    open_bus_decay_dots: u32,

    // Frame timing & NMI edge tracking
    scanline: u16,
    dot: u16,
    frame_count: u64,
    total_dots: u64,
    odd_frame: bool,
    prev_nmi_line: bool,
    nmi_pending: bool,
    suppress_vblank_this_frame: bool,

    // VRAM, Palette RAM & OAM
    mirroring: MirroringMode,
    ciram: [u8; CIRAM_BUFFER_BYTES],
    palette_ram: [u8; PALETTE_RAM_LEN],
    primary_oam: [u8; PRIMARY_OAM_BYTES],
    secondary_oam: [u8; SECONDARY_OAM_BYTES],
    secondary_count: u8,
    sprite_0_in_secondary: bool,
    sprite_0_on_current_line: bool,
    sprite_count_current_line: u8,
    active_sprites: [ActiveSprite; 8],

    // Background tile fetch latches & 16-bit shift registers
    bg_nt_latch: u8,
    bg_at_latch: u8,
    bg_lo_latch: u8,
    bg_hi_latch: u8,
    bg_shift_lo: u16,
    bg_shift_hi: u16,
    bg_attr_lo: u16,
    bg_attr_hi: u16,

    // PPU A12 edge tracking (for MMC3 scanline IRQ)
    last_a12: bool,
    a12_rising_edges: u64,

    // Rendered 256x240 framebuffers (boxed once at construction so size_of::<Ppu2C02>()
    // stays ~4.8 KiB on the stack and never causes debug stack overflow on Windows).
    frame_indices: Box<[u8]>,
    frame_emphasis: Box<[u8]>,
}

impl Default for Ppu2C02 {
    fn default() -> Self {
        Self::new_ppu(MirroringMode::Horizontal)
    }
}

impl Ppu2C02 {
    /// Creates a powered-on Ricoh 2C02 PPU with the given [`MirroringMode`].
    pub fn new_ppu(mirroring: MirroringMode) -> Self {
        Self {
            ppuctrl: 0,
            ppumask: 0,
            vblank_flag: false,
            sprite_0_hit: false,
            sprite_overflow: false,
            oam_addr: 0,
            v: 0,
            t: 0,
            fine_x: 0,
            write_latch: false,
            ppudata_read_buffer: 0,
            open_bus: 0,
            open_bus_decay_dots: 0,
            scanline: 0,
            dot: 0,
            frame_count: 0,
            total_dots: 0,
            odd_frame: false,
            prev_nmi_line: false,
            nmi_pending: false,
            suppress_vblank_this_frame: false,
            mirroring,
            ciram: [0u8; CIRAM_BUFFER_BYTES],
            palette_ram: [0u8; PALETTE_RAM_LEN],
            primary_oam: [0xFFu8; PRIMARY_OAM_BYTES],
            secondary_oam: [0xFFu8; SECONDARY_OAM_BYTES],
            secondary_count: 0,
            sprite_0_in_secondary: false,
            sprite_0_on_current_line: false,
            sprite_count_current_line: 0,
            active_sprites: [ActiveSprite::default(); 8],
            bg_nt_latch: 0,
            bg_at_latch: 0,
            bg_lo_latch: 0,
            bg_hi_latch: 0,
            bg_shift_lo: 0,
            bg_shift_hi: 0,
            bg_attr_lo: 0,
            bg_attr_hi: 0,
            last_a12: false,
            a12_rising_edges: 0,
            frame_indices: vec![0u8; FRAME_PIXEL_COUNT].into_boxed_slice(),
            frame_emphasis: vec![0u8; FRAME_PIXEL_COUNT].into_boxed_slice(),
        }
    }

    /// Performs a hardware-accurate warm reset (clears `PPUCTRL`, `PPUMASK`,
    /// scroll latches, read buffer, odd-frame flag, and timing counters while
    /// preserving CIRAM, palette RAM, and OAM like real 2C02 reset).
    pub fn ppu_reset(&mut self) {
        self.ppuctrl = 0;
        self.ppumask = 0;
        self.vblank_flag = false;
        self.sprite_0_hit = false;
        self.sprite_overflow = false;
        self.write_latch = false;
        self.fine_x = 0;
        self.t = 0;
        self.v = 0;
        self.ppudata_read_buffer = 0;
        self.open_bus = 0;
        self.open_bus_decay_dots = 0;
        self.scanline = 0;
        self.dot = 0;
        self.odd_frame = false;
        self.prev_nmi_line = false;
        self.nmi_pending = false;
        self.suppress_vblank_this_frame = false;
        self.secondary_oam.fill(0xFF);
        self.secondary_count = 0;
        self.sprite_0_in_secondary = false;
        self.sprite_0_on_current_line = false;
        self.sprite_count_current_line = 0;
        self.active_sprites.fill(ActiveSprite::default());
        self.bg_nt_latch = 0;
        self.bg_at_latch = 0;
        self.bg_lo_latch = 0;
        self.bg_hi_latch = 0;
        self.bg_shift_lo = 0;
        self.bg_shift_hi = 0;
        self.bg_attr_lo = 0;
        self.bg_attr_hi = 0;
        self.last_a12 = false;
    }

    /// Performs a full cold power-on reset clearing all RAM, OAM, palettes, and
    /// framebuffers in place with zero heap allocation while keeping the
    /// configured [`MirroringMode`].
    pub fn ppu_hard_reset(&mut self) {
        self.ppu_reset();
        self.oam_addr = 0;
        self.frame_count = 0;
        self.total_dots = 0;
        self.a12_rising_edges = 0;
        self.ciram.fill(0);
        self.palette_ram.fill(0);
        self.primary_oam.fill(0xFF);
        self.frame_indices.fill(0);
        self.frame_emphasis.fill(0);
    }

    /// Updates the active nametable [`MirroringMode`].
    pub fn ppu_set_mirroring(&mut self, mirroring: MirroringMode) {
        self.mirroring = mirroring;
    }

    /// Returns the active nametable [`MirroringMode`].
    pub const fn ppu_mirroring(&self) -> MirroringMode {
        self.mirroring
    }

    /// Current scanline (`0..262`).
    pub const fn ppu_scanline(&self) -> u16 {
        self.scanline
    }

    /// Current dot within the scanline (`0..341`).
    pub const fn ppu_dot(&self) -> u16 {
        self.dot
    }

    /// Number of completed NTSC frames.
    pub const fn ppu_frame_count(&self) -> u64 {
        self.frame_count
    }

    /// Monotonic count of PPU dots executed.
    pub const fn ppu_total_dots(&self) -> u64 {
        self.total_dots
    }

    /// True if the current frame is odd (subject to `339 -> 0` skip).
    pub const fn ppu_is_odd_frame(&self) -> bool {
        self.odd_frame
    }

    /// Current 15-bit Loopy VRAM address register `v`.
    pub const fn ppu_vram_addr(&self) -> u16 {
        self.v
    }

    /// Current 15-bit Loopy temporary VRAM address register `t`.
    pub const fn ppu_temp_addr(&self) -> u16 {
        self.t
    }

    /// Current 3-bit fine horizontal scroll `x` (`0..=7`).
    pub const fn ppu_fine_x(&self) -> u8 {
        self.fine_x
    }

    /// Current first/second write latch `w` (`$2005`/`$2006`).
    pub const fn ppu_write_latch(&self) -> bool {
        self.write_latch
    }

    /// Current `PPUCTRL` (`$2000`) value.
    pub const fn ppu_ctrl(&self) -> u8 {
        self.ppuctrl
    }

    /// Current `PPUMASK` (`$2001`) value.
    pub const fn ppu_mask(&self) -> u8 {
        self.ppumask
    }

    /// Current `OAMADDR` (`$2003`) value.
    pub const fn ppu_oam_addr(&self) -> u8 {
        self.oam_addr
    }

    /// Current open-bus dynamic latch byte.
    pub const fn ppu_open_bus(&self) -> u8 {
        self.open_bus
    }

    /// Current `PPUSTATUS.vblank` flag (bit 7).
    pub const fn ppu_vblank_flag(&self) -> bool {
        self.vblank_flag
    }

    /// Current `PPUSTATUS.sprite_0_hit` flag (bit 6).
    pub const fn ppu_sprite_0_hit(&self) -> bool {
        self.sprite_0_hit
    }

    /// Current `PPUSTATUS.sprite_overflow` flag (bit 5).
    pub const fn ppu_sprite_overflow(&self) -> bool {
        self.sprite_overflow
    }

    /// True when either background or sprite rendering is enabled (`PPUMASK & 0x18 != 0`).
    pub const fn ppu_rendering_enabled(&self) -> bool {
        (self.ppumask & 0x18) != 0
    }

    /// Returns whether an unconsumed edge-triggered NMI is pending.
    pub const fn ppu_nmi_pending(&self) -> bool {
        self.nmi_pending
    }

    /// Consumes and returns the pending edge-triggered NMI latch.
    pub fn ppu_take_nmi(&mut self) -> bool {
        let pending = self.nmi_pending;
        self.nmi_pending = false;
        pending
    }

    /// Cumulative PPU A12 rising-edge transitions (`0 -> 1`).
    pub const fn ppu_a12_rising_edges(&self) -> u64 {
        self.a12_rising_edges
    }

    /// Captures the explicit timing/status snapshot matching `sim-nes-ppu.warrant`.
    pub const fn ppu_timing_snapshot(&self) -> PpuTimingSnapshot {
        PpuTimingSnapshot {
            scanline: self.scanline,
            dot: self.dot,
            frame_count: self.frame_count,
            odd_frame: self.odd_frame,
            rendering_enabled: self.ppu_rendering_enabled(),
            vblank: self.vblank_flag,
            nmi_enable: (self.ppuctrl & 0x80) != 0,
            sprite_0_hit: self.sprite_0_hit,
            sprite_overflow: self.sprite_overflow,
        }
    }

    /// Validates that the internal scanline and dot counters satisfy hardware
    /// bounds (`scanline < 262 && dot < 341`).
    pub const fn ppu_validate_timing_state(&self) -> Result<(), PpuError> {
        if self.scanline >= SCANLINES_PER_FRAME || self.dot >= DOTS_PER_SCANLINE {
            Err(PpuError::InvalidScanlineOrDot {
                scanline: self.scanline,
                dot: self.dot,
            })
        } else {
            Ok(())
        }
    }

    /// Pure explicit state transition matching `step_one_dot` in `sim-nes-ppu.warrant`.
    ///
    /// # Errors
    ///
    /// Returns [`PpuError::InvalidScanlineOrDot`] if `state` violates bounds.
    pub const fn ppu_timing_state_step(
        state: PpuTimingSnapshot,
    ) -> Result<PpuTimingSnapshot, PpuError> {
        if state.scanline >= SCANLINES_PER_FRAME || state.dot >= DOTS_PER_SCANLINE {
            return Err(PpuError::InvalidScanlineOrDot {
                scanline: state.scanline,
                dot: state.dot,
            });
        }
        let next_vblank = if state.scanline == VBLANK_SCANLINE && state.dot == 1 {
            true
        } else if state.scanline == PRERENDER_SCANLINE && state.dot == 1 {
            false
        } else {
            state.vblank
        };
        let next_sprite_0 = if state.scanline == PRERENDER_SCANLINE && state.dot == 1 {
            false
        } else {
            state.sprite_0_hit
        };
        let next_overflow = if state.scanline == PRERENDER_SCANLINE && state.dot == 1 {
            false
        } else {
            state.sprite_overflow
        };
        let odd_skip = state.scanline == PRERENDER_SCANLINE
            && state.dot == 339
            && state.odd_frame
            && state.rendering_enabled;
        let end_of_frame = odd_skip || (state.scanline == PRERENDER_SCANLINE && state.dot == 340);
        let next_scanline = if end_of_frame {
            0
        } else if state.dot == 340 {
            state.scanline + 1
        } else {
            state.scanline
        };
        let next_dot = if end_of_frame || state.dot == 340 {
            0
        } else {
            state.dot + 1
        };
        let next_frames = if end_of_frame {
            state.frame_count.saturating_add(1)
        } else {
            state.frame_count
        };
        let next_odd = if end_of_frame {
            !state.odd_frame
        } else {
            state.odd_frame
        };
        Ok(PpuTimingSnapshot {
            scanline: next_scanline,
            dot: next_dot,
            frame_count: next_frames,
            odd_frame: next_odd,
            rendering_enabled: state.rendering_enabled,
            vblank: next_vblank,
            nmi_enable: state.nmi_enable,
            sprite_0_hit: next_sprite_0,
            sprite_overflow: next_overflow,
        })
    }

    /// Reads one byte from nametable CIRAM using active [`MirroringMode`].
    pub fn ppu_read_ciram(&self, addr: u16) -> u8 {
        let idx = self.mirroring.nametable_ciram_index(addr);
        self.ciram[idx]
    }

    /// Writes one byte to nametable CIRAM using active [`MirroringMode`].
    pub fn ppu_write_ciram(&mut self, addr: u16, val: u8) {
        let idx = self.mirroring.nametable_ciram_index(addr);
        self.ciram[idx] = val;
    }

    /// Reads one 6-bit color index from internal palette RAM (`$3F00`–`$3FFF`)
    /// with backdrop aliasing and `PPUMASK` greyscale masking applied.
    pub fn ppu_read_palette(&self, addr: u16) -> u8 {
        let idx = mask_palette_address(addr);
        let raw = self.palette_ram[idx] & 0x3F;
        if (self.ppumask & 0x01) != 0 {
            raw & 0x30
        } else {
            raw
        }
    }

    /// Writes one 6-bit color index into internal palette RAM (`$3F00`–`$3FFF`)
    /// with hardware backdrop aliasing (`$3F10/$14/$18/$1C` -> `$3F00/$04/$08/$0C`).
    pub fn ppu_write_palette(&mut self, addr: u16, val: u8) {
        let idx = mask_palette_address(addr);
        self.palette_ram[idx] = val & 0x3F;
    }

    /// Reads one byte from primary OAM, masking unimplemented attribute bits 2–4
    /// on byte 2 of every 4-byte sprite entry.
    pub fn ppu_read_oam(&self, index: u8) -> u8 {
        let val = self.primary_oam[index as usize];
        if (index & 0x03) == 0x02 {
            val & 0xE3
        } else {
            val
        }
    }

    /// Writes one byte into primary OAM, masking unimplemented attribute bits 2–4
    /// on byte 2 of every 4-byte sprite entry.
    pub fn ppu_write_oam(&mut self, index: u8, val: u8) {
        let masked = if (index & 0x03) == 0x02 {
            val & 0xE3
        } else {
            val
        };
        self.primary_oam[index as usize] = masked;
    }

    /// Executes an authentic `$4014` OAM DMA page transfer of 256 bytes into
    /// primary OAM starting at `oam_addr` (wrapping mod 256).
    ///
    /// Returns the CPU DMA stall cycle count (`513` on even CPU cycle, `514` on
    /// odd CPU cycle). Validates `page_bytes.len() == 256` before mutating OAM.
    ///
    /// # Errors
    ///
    /// Returns [`PpuError::BufferTooSmall`] if `page_bytes.len() < 256`, or
    /// [`PpuError::OutOfBounds`] if `page_bytes.len() > 256`.
    pub fn ppu_oam_dma(&mut self, page_bytes: &[u8], odd_cpu_cycle: bool) -> Result<u16, PpuError> {
        if page_bytes.len() < PRIMARY_OAM_BYTES {
            return Err(PpuError::BufferTooSmall {
                required: PRIMARY_OAM_BYTES,
                actual: page_bytes.len(),
            });
        }
        if page_bytes.len() > PRIMARY_OAM_BYTES {
            return Err(PpuError::OutOfBounds {
                index: page_bytes.len(),
                limit: PRIMARY_OAM_BYTES,
            });
        }
        let base = self.oam_addr;
        for (i, &byte) in page_bytes.iter().enumerate() {
            let dst = base.wrapping_add(i as u8);
            self.ppu_write_oam(dst, byte);
        }
        Ok(if odd_cpu_cycle { 514 } else { 513 })
    }

    /// Reads a PPU MMIO register (`addr & 0x0007`, mirrored across `$2000`–`$3FFF`).
    pub fn ppu_mmio_read(&mut self, addr: u16, chr: &mut dyn ChrBus) -> u8 {
        match addr & 0x0007 {
            // $2002 PPUSTATUS
            2 => {
                // Dot 0/1 VBlank race suppression at scanline 241:
                // - Reading at 241:0 returns vblank=0 and suppresses VBlank/NMI this frame.
                // - Reading at 241:1 clears VBlank and suppresses NMI for this frame.
                let mut reported_vblank = self.vblank_flag;
                if self.scanline == VBLANK_SCANLINE && self.dot == 0 {
                    reported_vblank = false;
                    self.suppress_vblank_this_frame = true;
                } else if self.scanline == VBLANK_SCANLINE && self.dot == 1 {
                    self.suppress_vblank_this_frame = true;
                    self.nmi_pending = false;
                }

                let status_top = (u8::from(reported_vblank) << 7)
                    | (u8::from(self.sprite_0_hit) << 6)
                    | (u8::from(self.sprite_overflow) << 5);
                let result = status_top | (self.open_bus & 0x1F);

                self.vblank_flag = false;
                self.write_latch = false;
                self.update_nmi_line();

                self.open_bus = (self.open_bus & 0x1F) | status_top;
                self.open_bus_decay_dots = 0;
                result
            }
            // $2004 OAMDATA
            4 => {
                let val = self.ppu_read_oam(self.oam_addr);
                self.open_bus = val;
                self.open_bus_decay_dots = 0;
                val
            }
            // $2007 PPUDATA
            7 => {
                let v_addr = self.v & 0x3FFF;
                let result = if v_addr >= 0x3F00 {
                    // Palette reads bypass the 1-byte buffer, keeping top 2 bits
                    // from open bus, while refreshing the buffer with the
                    // underlying mirrored nametable byte ($2F00-$2FFF).
                    self.ppudata_read_buffer = self.ppu_read_ciram(v_addr & 0x2FFF);
                    let pal = self.ppu_read_palette(v_addr) & 0x3F;
                    (self.open_bus & 0xC0) | pal
                } else {
                    let buffered = self.ppudata_read_buffer;
                    self.ppudata_read_buffer = self.vram_read_internal(v_addr, chr);
                    buffered
                };
                self.increment_ppudata_v(chr);
                self.open_bus = result;
                self.open_bus_decay_dots = 0;
                result
            }
            // Write-only registers ($2000, $2001, $2003, $2005, $2006) return open bus
            _ => self.open_bus,
        }
    }

    /// Writes a PPU MMIO register (`addr & 0x0007`, mirrored across `$2000`–`$3FFF`).
    pub fn ppu_mmio_write(&mut self, addr: u16, val: u8, chr: &mut dyn ChrBus) {
        self.open_bus = val;
        self.open_bus_decay_dots = 0;
        match addr & 0x0007 {
            // $2000 PPUCTRL
            0 => {
                self.ppuctrl = val;
                self.t = (self.t & !0x0C00) | (((val as u16) & 0x0003) << 10);
                self.update_nmi_line();
            }
            // $2001 PPUMASK
            1 => {
                self.ppumask = val;
            }
            // $2003 OAMADDR
            3 => {
                self.oam_addr = val;
            }
            // $2004 OAMDATA
            4 => {
                self.ppu_write_oam(self.oam_addr, val);
                self.oam_addr = self.oam_addr.wrapping_add(1);
            }
            // $2005 PPUSCROLL
            5 => {
                if !self.write_latch {
                    self.t = (self.t & !0x001F) | ((val as u16) >> 3);
                    self.fine_x = val & 0x07;
                    self.write_latch = true;
                } else {
                    self.t = (self.t & !0x73E0)
                        | (((val as u16) & 0x0007) << 12)
                        | (((val as u16) & 0x00F8) << 2);
                    self.write_latch = false;
                }
            }
            // $2006 PPUADDR
            6 => {
                if !self.write_latch {
                    self.t = (self.t & 0x00FF) | (((val as u16) & 0x003F) << 8);
                    self.write_latch = true;
                } else {
                    self.t = (self.t & 0xFF00) | (val as u16);
                    self.v = self.t & 0x7FFF;
                    self.write_latch = false;
                    self.observe_a12(self.v, chr);
                }
            }
            // $2007 PPUDATA
            7 => {
                let v_addr = self.v & 0x3FFF;
                self.vram_write_internal(v_addr, val, chr);
                self.increment_ppudata_v(chr);
            }
            // $2002 PPUSTATUS is read-only (writes only feed open bus)
            _ => {}
        }
    }

    /// Checked MMIO read requiring `addr` to lie within `$2000`–`$3FFF`.
    ///
    /// # Errors
    ///
    /// Returns [`PpuError::InvalidRegisterAddress`] if `addr` is outside `$2000..=$3FFF`.
    pub fn ppu_mmio_read_checked(
        &mut self,
        addr: u16,
        chr: &mut dyn ChrBus,
    ) -> Result<u8, PpuError> {
        if !(0x2000..=0x3FFF).contains(&addr) {
            return Err(PpuError::InvalidRegisterAddress { addr });
        }
        Ok(self.ppu_mmio_read(addr, chr))
    }

    /// Checked MMIO write requiring `addr` to lie within `$2000`–`$3FFF`.
    ///
    /// # Errors
    ///
    /// Returns [`PpuError::InvalidRegisterAddress`] if `addr` is outside `$2000..=$3FFF`.
    pub fn ppu_mmio_write_checked(
        &mut self,
        addr: u16,
        val: u8,
        chr: &mut dyn ChrBus,
    ) -> Result<(), PpuError> {
        if !(0x2000..=0x3FFF).contains(&addr) {
            return Err(PpuError::InvalidRegisterAddress { addr });
        }
        self.ppu_mmio_write(addr, val, chr);
        Ok(())
    }

    /// Advances the PPU by `dots` cycles (bounded by [`MAX_STEP_DOTS`]).
    ///
    /// Validates `dots <= MAX_STEP_DOTS` and timing invariants before mutating
    /// any state, guaranteeing byte-for-byte preservation on `Err`.
    ///
    /// # Errors
    ///
    /// Returns [`PpuError::StepBudgetExceeded`] if `dots > MAX_STEP_DOTS`, or
    /// [`PpuError::InvalidScanlineOrDot`] if state is corrupted.
    pub fn ppu_step_dots(
        &mut self,
        dots: u32,
        chr: &mut dyn ChrBus,
    ) -> Result<StepReport, PpuError> {
        if dots > MAX_STEP_DOTS {
            return Err(PpuError::StepBudgetExceeded {
                requested: dots,
                max: MAX_STEP_DOTS,
            });
        }
        self.ppu_validate_timing_state()?;
        let mut nmi_edges = 0u32;
        let mut remaining = dots;
        while remaining > 0 {
            if self.step_single_dot(chr) {
                nmi_edges = nmi_edges.saturating_add(1);
            }
            remaining -= 1;
        }
        Ok(StepReport {
            dots_executed: dots,
            frames_completed: self.frame_count,
            nmi_edges,
            a12_rising_edges: self.a12_rising_edges,
            sprite_0_hit: self.sprite_0_hit,
            sprite_overflow: self.sprite_overflow,
            vblank: self.vblank_flag,
        })
    }

    /// Advances the PPU by `cycles * 3` PPU dots (NTSC 3:1 PPU:CPU clock ratio),
    /// bounded by [`MAX_STEP_CPU_CYCLES`].
    ///
    /// # Errors
    ///
    /// Returns [`PpuError::StepBudgetExceeded`] if `cycles > MAX_STEP_CPU_CYCLES`.
    pub fn ppu_step_cpu_cycles(
        &mut self,
        cycles: u32,
        chr: &mut dyn ChrBus,
    ) -> Result<StepReport, PpuError> {
        if cycles > MAX_STEP_CPU_CYCLES {
            return Err(PpuError::StepBudgetExceeded {
                requested: cycles,
                max: MAX_STEP_CPU_CYCLES,
            });
        }
        self.ppu_step_dots(cycles * 3, chr)
    }

    /// Advances the PPU until `frame_count` increments by 1 (one full NTSC
    /// frame of 89,342 or 89,341 dots).
    ///
    /// # Errors
    ///
    /// Returns [`PpuError::InvalidScanlineOrDot`] if timing state is out of range.
    pub fn ppu_step_frame(&mut self, chr: &mut dyn ChrBus) -> Result<StepReport, PpuError> {
        self.ppu_validate_timing_state()?;
        let start_frame = self.frame_count;
        let mut dots_executed = 0u32;
        let mut nmi_edges = 0u32;
        let max_frame_dots = (SCANLINES_PER_FRAME as u32) * (DOTS_PER_SCANLINE as u32);
        while self.frame_count == start_frame && dots_executed < max_frame_dots {
            if self.step_single_dot(chr) {
                nmi_edges = nmi_edges.saturating_add(1);
            }
            dots_executed += 1;
        }
        Ok(StepReport {
            dots_executed,
            frames_completed: self.frame_count,
            nmi_edges,
            a12_rising_edges: self.a12_rising_edges,
            sprite_0_hit: self.sprite_0_hit,
            sprite_overflow: self.sprite_overflow,
            vblank: self.vblank_flag,
        })
    }

    /// Read-only view of the `256 x 240` rendered 6-bit NES master palette
    /// index framebuffer (`61_440` bytes).
    pub fn ppu_frame_indices(&self) -> &[u8] {
        &self.frame_indices
    }

    /// Read-only view of the `256 x 240` per-pixel `PPUMASK` emphasis mask
    /// (`bits 0..=2` corresponding to `PPUMASK` bits `5..=7`).
    pub fn ppu_frame_emphasis(&self) -> &[u8] {
        &self.frame_emphasis
    }

    /// Blits the rendered `256 x 240` frame into a caller-owned
    /// [`PixelContainer`] using [`palette_indexed`] and applying per-pixel RGB
    /// emphasis tinting, with **zero heap allocation**.
    ///
    /// # Errors
    ///
    /// Returns [`PpuError::InvalidDimensions`] if `dst` is not `256 x 240`, or
    /// [`PpuError::ContainerMismatch`] if `dst.data.len() != 245_760`.
    pub fn ppu_blit_to_container(&self, dst: &mut PixelContainer) -> Result<(), PpuError> {
        if dst.width != SCREEN_WIDTH as u32 || dst.height != SCREEN_HEIGHT as u32 {
            return Err(PpuError::InvalidDimensions {
                width: dst.width,
                height: dst.height,
            });
        }
        if dst.data.len() != FRAME_RGBA_BYTES {
            return Err(PpuError::ContainerMismatch {
                expected_bytes: FRAME_RGBA_BYTES,
                actual_bytes: dst.data.len(),
            });
        }
        let img = IndexedImage::view(
            BitDepth::Bpp8,
            SCREEN_WIDTH as u32,
            SCREEN_HEIGHT as u32,
            SCREEN_WIDTH,
            &self.frame_indices,
        )
        .map_err(|_| PpuError::CorruptedStateInvariant)?;
        let master = build_master_palette();
        blit_indexed_to_container(&img, &master, BLIT_OPAQUE, dst, 0, 0)
            .map_err(|_| PpuError::CorruptedStateInvariant)?;

        // Apply per-pixel RGB emphasis tinting where PPUMASK bits 5..=7 were active.
        for (idx, &emp) in self.frame_emphasis.iter().enumerate() {
            if (emp & 0x07) != 0 {
                let base = idx * 4;
                if let Some(px) = dst.data.get_mut(base..base + 4) {
                    let tinted = apply_color_emphasis([px[0], px[1], px[2], px[3]], emp);
                    px[0] = tinted[0];
                    px[1] = tinted[1];
                    px[2] = tinted[2];
                    px[3] = tinted[3];
                }
            }
        }
        Ok(())
    }

    /// Blits the rendered `256 x 240` frame as packed RGBA8 bytes into a
    /// caller-owned byte slice (`>= 245_760` bytes) with zero heap allocation.
    ///
    /// Returns [`FRAME_RGBA_BYTES`] on success.
    ///
    /// # Errors
    ///
    /// Returns [`PpuError::BufferTooSmall`] if `out.len() < FRAME_RGBA_BYTES`.
    pub fn ppu_blit_to_rgba_slice(&self, out: &mut [u8]) -> Result<usize, PpuError> {
        if out.len() < FRAME_RGBA_BYTES {
            return Err(PpuError::BufferTooSmall {
                required: FRAME_RGBA_BYTES,
                actual: out.len(),
            });
        }
        for i in 0..FRAME_PIXEL_COUNT {
            let color = crate::palette::master_palette_entry(self.frame_indices[i]);
            let tinted = apply_color_emphasis(color, self.frame_emphasis[i]);
            let base = i * 4;
            if let Some(dst) = out.get_mut(base..base + 4) {
                dst.copy_from_slice(&tinted);
            }
        }
        Ok(FRAME_RGBA_BYTES)
    }

    // -----------------------------------------------------------------------
    // Internal hardware helpers
    // -----------------------------------------------------------------------

    fn observe_a12(&mut self, addr: u16, chr: &mut dyn ChrBus) {
        let a12 = (addr & 0x1000) != 0;
        if a12 && !self.last_a12 {
            self.a12_rising_edges = self.a12_rising_edges.saturating_add(1);
            chr.on_a12_rising_edge(self.total_dots);
        }
        self.last_a12 = a12;
    }

    fn chr_read_observed(&mut self, addr: u16, chr: &mut dyn ChrBus) -> u8 {
        let masked = addr & 0x1FFF;
        self.observe_a12(masked, chr);
        chr.chr_read(masked)
    }

    fn vram_read_internal(&mut self, addr: u16, chr: &mut dyn ChrBus) -> u8 {
        let masked = addr & 0x3FFF;
        if masked < 0x2000 {
            self.chr_read_observed(masked, chr)
        } else if masked < 0x3F00 {
            self.observe_a12(masked, chr);
            self.ppu_read_ciram(masked)
        } else {
            self.ppu_read_palette(masked)
        }
    }

    fn vram_write_internal(&mut self, addr: u16, val: u8, chr: &mut dyn ChrBus) {
        let masked = addr & 0x3FFF;
        if masked < 0x2000 {
            self.observe_a12(masked, chr);
            chr.chr_write(masked, val);
        } else if masked < 0x3F00 {
            self.observe_a12(masked, chr);
            self.ppu_write_ciram(masked, val);
        } else {
            self.ppu_write_palette(masked, val);
        }
    }

    fn increment_ppudata_v(&mut self, chr: &mut dyn ChrBus) {
        let during_rendering = self.ppu_rendering_enabled()
            && (self.scanline < SCREEN_HEIGHT as u16 || self.scanline == PRERENDER_SCANLINE);
        if during_rendering {
            self.increment_coarse_x();
            self.increment_fine_y();
        } else {
            let inc = if (self.ppuctrl & 0x04) != 0 { 32 } else { 1 };
            self.v = self.v.wrapping_add(inc) & 0x7FFF;
        }
        self.observe_a12(self.v, chr);
    }

    fn update_nmi_line(&mut self) -> bool {
        let line = ((self.ppuctrl & 0x80) != 0) && self.vblank_flag;
        let rising = !self.prev_nmi_line && line;
        self.prev_nmi_line = line;
        if rising {
            self.nmi_pending = true;
        }
        rising
    }

    fn increment_coarse_x(&mut self) {
        if (self.v & 0x001F) == 31 {
            self.v &= !0x001F;
            self.v ^= 0x0400;
        } else {
            self.v = self.v.wrapping_add(1);
        }
    }

    fn increment_fine_y(&mut self) {
        if (self.v & 0x7000) != 0x7000 {
            self.v = self.v.wrapping_add(0x1000);
        } else {
            self.v &= !0x7000;
            let mut y = (self.v & 0x03E0) >> 5;
            if y == 29 {
                y = 0;
                self.v ^= 0x0800;
            } else if y == 31 {
                y = 0;
            } else {
                y += 1;
            }
            self.v = (self.v & !0x03E0) | (y << 5);
        }
    }

    fn transfer_horizontal(&mut self) {
        self.v = (self.v & !0x041F) | (self.t & 0x041F);
    }

    fn transfer_vertical(&mut self) {
        self.v = (self.v & !0x7BE0) | (self.t & 0x7BE0);
    }

    fn reload_bg_shifters(&mut self) {
        self.bg_shift_lo = (self.bg_shift_lo & 0xFF00) | (self.bg_lo_latch as u16);
        self.bg_shift_hi = (self.bg_shift_hi & 0xFF00) | (self.bg_hi_latch as u16);
        let attr_lo_fill = if (self.bg_at_latch & 0x01) != 0 {
            0x00FF
        } else {
            0x0000
        };
        let attr_hi_fill = if (self.bg_at_latch & 0x02) != 0 {
            0x00FF
        } else {
            0x0000
        };
        self.bg_attr_lo = (self.bg_attr_lo & 0xFF00) | attr_lo_fill;
        self.bg_attr_hi = (self.bg_attr_hi & 0xFF00) | attr_hi_fill;
    }

    fn shift_bg_shifters(&mut self) {
        self.bg_shift_lo <<= 1;
        self.bg_shift_hi <<= 1;
        self.bg_attr_lo <<= 1;
        self.bg_attr_hi <<= 1;
    }

    fn run_bg_tile_fetch(&mut self, dot: u16, chr: &mut dyn ChrBus) {
        match dot & 0x0007 {
            1 => {
                let nt_addr = 0x2000 | (self.v & 0x0FFF);
                self.bg_nt_latch = self.ppu_read_ciram(nt_addr);
            }
            3 => {
                let at_addr = 0x23C0
                    | (self.v & 0x0C00)
                    | ((self.v >> 4) & 0x0038)
                    | ((self.v >> 2) & 0x0007);
                let byte = self.ppu_read_ciram(at_addr);
                let shift = ((self.v >> 4) & 0x04) | (self.v & 0x02);
                self.bg_at_latch = (byte >> shift) & 0x03;
            }
            5 => {
                let bg_table = if (self.ppuctrl & 0x10) != 0 {
                    0x1000u16
                } else {
                    0x0000u16
                };
                let fine_y = (self.v >> 12) & 0x0007;
                let addr = bg_table | ((self.bg_nt_latch as u16) << 4) | fine_y;
                self.bg_lo_latch = self.chr_read_observed(addr, chr);
            }
            7 => {
                let bg_table = if (self.ppuctrl & 0x10) != 0 {
                    0x1000u16
                } else {
                    0x0000u16
                };
                let fine_y = (self.v >> 12) & 0x0007;
                let addr = bg_table | ((self.bg_nt_latch as u16) << 4) | fine_y | 8;
                self.bg_hi_latch = self.chr_read_observed(addr, chr);
            }
            0 => {
                self.reload_bg_shifters();
                self.increment_coarse_x();
            }
            _ => {}
        }
    }

    fn evaluate_sprite_slot(&mut self, slot: usize) {
        let base = slot * 4;
        let y = self.primary_oam[base] as u16;
        let sprite_height: u16 = if (self.ppuctrl & 0x20) != 0 { 16 } else { 8 };
        if self.scanline >= y && self.scanline < y + sprite_height {
            if self.secondary_count < 8 {
                let dst = (self.secondary_count as usize) * 4;
                self.secondary_oam[dst] = self.primary_oam[base];
                self.secondary_oam[dst + 1] = self.primary_oam[base + 1];
                self.secondary_oam[dst + 2] = self.primary_oam[base + 2];
                self.secondary_oam[dst + 3] = self.primary_oam[base + 3];
                if slot == 0 {
                    self.sprite_0_in_secondary = true;
                }
                self.secondary_count += 1;
            } else {
                self.sprite_overflow = true;
            }
        }
    }

    fn sprite_pattern_addr(&self, slot: usize, high_plane: bool) -> u16 {
        let base = slot * 4;
        let sprite_y = self.secondary_oam[base] as u16;
        let tile = self.secondary_oam[base + 1];
        let attr = self.secondary_oam[base + 2];
        let v_flip = (attr & 0x80) != 0;
        let plane_offset = if high_plane { 8u16 } else { 0u16 };
        let sprite_8x16 = (self.ppuctrl & 0x20) != 0;

        if !sprite_8x16 {
            let table = if (self.ppuctrl & 0x08) != 0 {
                0x1000u16
            } else {
                0x0000u16
            };
            let raw_row = self.scanline.saturating_sub(sprite_y) & 0x07;
            let row = if v_flip { 7 - raw_row } else { raw_row };
            table | ((tile as u16) << 4) | row | plane_offset
        } else {
            let table = if (tile & 0x01) != 0 {
                0x1000u16
            } else {
                0x0000u16
            };
            let raw_row = self.scanline.saturating_sub(sprite_y) & 0x0F;
            let row = if v_flip { 15 - raw_row } else { raw_row };
            let tile_base = (tile & 0xFE) as u16 + if row >= 8 { 1 } else { 0 };
            table | (tile_base << 4) | (row & 0x07) | plane_offset
        }
    }

    fn fetch_sprite_phase(&mut self, dot: u16, chr: &mut dyn ChrBus) {
        let rel = dot - 257;
        let slot = (rel / 8) as usize;
        let phase = rel % 8;
        if slot >= 8 {
            return;
        }
        let is_active =
            self.scanline < SCREEN_HEIGHT as u16 && slot < self.secondary_count as usize;
        match phase {
            5 => {
                if is_active {
                    let addr = self.sprite_pattern_addr(slot, false);
                    let lo = self.chr_read_observed(addr, chr);
                    let base = slot * 4;
                    let attr = self.secondary_oam[base + 2];
                    let x = self.secondary_oam[base + 3];
                    self.active_sprites[slot].x = x;
                    self.active_sprites[slot].palette_and_prio = attr;
                    self.active_sprites[slot].is_sprite_0 = slot == 0 && self.sprite_0_in_secondary;
                    self.active_sprites[slot].pattern_lo = if (attr & 0x40) != 0 {
                        lo.reverse_bits()
                    } else {
                        lo
                    };
                } else {
                    let dummy_table = if (self.ppuctrl & 0x08) != 0 {
                        0x1000u16
                    } else {
                        0x0000u16
                    };
                    let _ = self.chr_read_observed(dummy_table | 0x0FF0, chr);
                }
            }
            7 => {
                if is_active {
                    let addr = self.sprite_pattern_addr(slot, true);
                    let hi = self.chr_read_observed(addr, chr);
                    let attr = self.active_sprites[slot].palette_and_prio;
                    self.active_sprites[slot].pattern_hi = if (attr & 0x40) != 0 {
                        hi.reverse_bits()
                    } else {
                        hi
                    };
                } else {
                    let dummy_table = if (self.ppuctrl & 0x08) != 0 {
                        0x1000u16
                    } else {
                        0x0000u16
                    };
                    let _ = self.chr_read_observed(dummy_table | 0x0FF8, chr);
                }
            }
            _ => {}
        }
    }

    fn render_visible_pixel(&mut self, x: usize, y: usize) {
        let show_bg = (self.ppumask & 0x08) != 0;
        let show_sp = (self.ppumask & 0x10) != 0;
        let show_bg_left = (self.ppumask & 0x02) != 0;
        let show_sp_left = (self.ppumask & 0x04) != 0;

        let mut bg_pixel = 0u8;
        let mut bg_palette = 0u8;
        if show_bg && (x >= 8 || show_bg_left) {
            let bit_idx = 15 - (self.fine_x & 0x07);
            let p0 = ((self.bg_shift_lo >> bit_idx) & 1) as u8;
            let p1 = ((self.bg_shift_hi >> bit_idx) & 1) as u8;
            let a0 = ((self.bg_attr_lo >> bit_idx) & 1) as u8;
            let a1 = ((self.bg_attr_hi >> bit_idx) & 1) as u8;
            bg_pixel = (p1 << 1) | p0;
            bg_palette = (a1 << 1) | a0;
        }

        let mut sp_pixel = 0u8;
        let mut sp_palette = 0u8;
        let mut sp_behind_bg = false;
        let mut sprite_0_opaque = false;

        if show_sp && (x >= 8 || show_sp_left) {
            let count = (self.sprite_count_current_line as usize).min(8);
            for idx in 0..count {
                let sp = self.active_sprites[idx];
                let sx = sp.x as usize;
                if x >= sx && x < sx + 8 {
                    let col = x - sx;
                    let bit = 7 - col;
                    let p0 = (sp.pattern_lo >> bit) & 1;
                    let p1 = (sp.pattern_hi >> bit) & 1;
                    let px_val = (p1 << 1) | p0;
                    if px_val != 0 {
                        if sp.is_sprite_0 {
                            sprite_0_opaque = true;
                        }
                        if sp_pixel == 0 {
                            sp_pixel = px_val;
                            sp_palette = sp.palette_and_prio & 0x03;
                            sp_behind_bg = (sp.palette_and_prio & 0x20) != 0;
                        }
                    }
                }
            }
        }

        // Pixel-accurate Sprite 0 hit:
        // Requires both BG & sprites enabled, x < 255, left-8px masks satisfied,
        // and non-zero opaque pixels on both BG and sprite 0.
        if show_bg
            && show_sp
            && x < 255
            && (x >= 8 || (show_bg_left && show_sp_left))
            && bg_pixel != 0
            && sprite_0_opaque
        {
            self.sprite_0_hit = true;
        }

        let final_color_idx = if bg_pixel == 0 && sp_pixel == 0 {
            if !self.ppu_rendering_enabled() && (self.v & 0x3FFF) >= 0x3F00 {
                self.ppu_read_palette(self.v)
            } else {
                self.ppu_read_palette(0x3F00)
            }
        } else if bg_pixel == 0 && sp_pixel != 0 {
            self.ppu_read_palette(0x3F10 + ((sp_palette as u16) << 2) + sp_pixel as u16)
        } else if bg_pixel != 0 && sp_pixel == 0 {
            self.ppu_read_palette(0x3F00 + ((bg_palette as u16) << 2) + bg_pixel as u16)
        } else if !sp_behind_bg {
            self.ppu_read_palette(0x3F10 + ((sp_palette as u16) << 2) + sp_pixel as u16)
        } else {
            self.ppu_read_palette(0x3F00 + ((bg_palette as u16) << 2) + bg_pixel as u16)
        };

        let pixel_pos = y * SCREEN_WIDTH + x;
        self.frame_indices[pixel_pos] = final_color_idx & 0x3F;
        self.frame_emphasis[pixel_pos] = (self.ppumask >> 5) & 0x07;
    }

    fn step_single_dot(&mut self, chr: &mut dyn ChrBus) -> bool {
        let mut nmi_edge = false;
        let rendering = self.ppu_rendering_enabled();
        let scanline = self.scanline;
        let dot = self.dot;

        // Open-bus dynamic latch decay
        if self.open_bus != 0 {
            self.open_bus_decay_dots = self.open_bus_decay_dots.saturating_add(1);
            if self.open_bus_decay_dots >= OPEN_BUS_DECAY_DOTS {
                self.open_bus = 0;
                self.open_bus_decay_dots = 0;
            }
        }

        // VBlank set at scanline 241 dot 1
        if scanline == VBLANK_SCANLINE && dot == 1 {
            if !self.suppress_vblank_this_frame {
                self.vblank_flag = true;
                nmi_edge = self.update_nmi_line();
            }
        } else if scanline == VBLANK_SCANLINE && dot == 2 {
            self.suppress_vblank_this_frame = false;
        }

        // Pre-render scanline flag clears at dot 1
        if scanline == PRERENDER_SCANLINE && dot == 1 {
            self.vblank_flag = false;
            self.sprite_0_hit = false;
            self.sprite_overflow = false;
            self.suppress_vblank_this_frame = false;
            self.nmi_pending = false;
            self.update_nmi_line();
        }

        // Visible scanlines (0..240) and Pre-render scanline (261)
        let is_visible_line = scanline < SCREEN_HEIGHT as u16;
        let is_render_line = is_visible_line || scanline == PRERENDER_SCANLINE;

        if is_visible_line && (1..=256).contains(&dot) {
            self.render_visible_pixel((dot - 1) as usize, scanline as usize);
        }

        if is_render_line && rendering {
            // Background shifts & tile fetches
            if (1..=256).contains(&dot) || (321..=336).contains(&dot) {
                self.shift_bg_shifters();
                self.run_bg_tile_fetch(dot, chr);
            }
            if dot == 256 {
                self.increment_fine_y();
            }
            if dot == 257 {
                self.transfer_horizontal();
            }

            // Secondary OAM clear & sprite evaluation on visible scanlines
            if is_visible_line {
                if dot == 64 {
                    self.secondary_oam.fill(0xFF);
                    self.secondary_count = 0;
                    self.sprite_0_in_secondary = false;
                } else if (65..=192).contains(&dot) && ((dot - 65) & 1) == 0 {
                    let slot = ((dot - 65) >> 1) as usize;
                    self.evaluate_sprite_slot(slot);
                }
            }

            // Sprite pattern fetches during dots 257..=320
            if (257..=320).contains(&dot) {
                self.oam_addr = 0;
                self.fetch_sprite_phase(dot, chr);
                if dot == 320 {
                    if is_visible_line {
                        self.sprite_count_current_line = self.secondary_count;
                        self.sprite_0_on_current_line = self.sprite_0_in_secondary;
                    } else {
                        self.sprite_count_current_line = 0;
                        self.sprite_0_on_current_line = false;
                    }
                }
            }

            // Pre-render vertical scroll reload (dots 280..=304)
            if scanline == PRERENDER_SCANLINE && (280..=304).contains(&dot) {
                self.transfer_vertical();
            }
        } else if is_render_line && !rendering && is_visible_line && dot == 320 {
            self.sprite_count_current_line = 0;
            self.sprite_0_on_current_line = false;
        }

        // Advance dot & scanline counters (with odd-frame cycle skip at 261:339)
        self.total_dots = self.total_dots.saturating_add(1);
        let odd_skip = scanline == PRERENDER_SCANLINE && dot == 339 && self.odd_frame && rendering;
        if odd_skip || (scanline == PRERENDER_SCANLINE && dot == 340) {
            self.scanline = 0;
            self.dot = 0;
            self.frame_count = self.frame_count.saturating_add(1);
            self.odd_frame = !self.odd_frame;
        } else if dot == 340 {
            self.scanline += 1;
            self.dot = 0;
        } else {
            self.dot += 1;
        }

        nmi_edge
    }
}
