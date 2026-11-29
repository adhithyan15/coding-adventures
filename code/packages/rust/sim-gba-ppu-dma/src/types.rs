//! Core constants, enums, error types, and pure arithmetic helpers for `sim-gba-ppu-dma`.

use core::fmt;

/// GBA LCD width in pixels.
pub const LCD_WIDTH: usize = 240;

/// GBA LCD height in pixels.
pub const LCD_HEIGHT: usize = 160;

/// Total number of pixels in one GBA LCD frame (`240 * 160 = 38_400`).
pub const FRAME_PIXELS: usize = LCD_WIDTH * LCD_HEIGHT;

/// Exact byte length of a `PixelContainer(240, 160)` RGBA8 buffer (`153_600` bytes).
pub const FRAME_RGBA_BYTES: usize = FRAME_PIXELS * 4;

/// Number of visible scanlines (`0..=159`).
pub const VISIBLE_SCANLINES: u16 = 160;

/// Total number of scanlines per frame (`0..=227`).
pub const TOTAL_SCANLINES: u16 = 228;

/// Number of CPU cycles during the visible HDraw period of one scanline.
pub const HDRAW_CYCLES: u16 = 960;

/// Number of CPU cycles during the HBlank period of one scanline.
pub const HBLANK_CYCLES: u16 = 272;

/// Total CPU cycles per scanline (`960 + 272 = 1_232`).
pub const CYCLES_PER_SCANLINE: u32 = 1_232;

/// Total CPU cycles per full GBA frame (`228 * 1_232 = 280_896`).
pub const CYCLES_PER_FRAME: u32 = 280_896;

/// Hard upper bound on `step_cycles` per call (`CWE-400` / `CWE-835`).
pub const MAX_STEP_CYCLES: u32 = 1_000_000;

/// Maximum DMA transfer word count for channels 0, 1, and 2 (`0x4000`).
pub const DMA_MAX_WORDS_012: u32 = 16_384;

/// Maximum DMA transfer word count for channel 3 (`0x1_0000`).
pub const DMA_MAX_WORDS_3: u32 = 65_536;

/// Base address of GBA Palette RAM (1 KiB).
pub const PRAM_BASE: u32 = 0x0500_0000;

/// Size of GBA Palette RAM in bytes (1 KiB).
pub const PRAM_SIZE: usize = 1024;

/// Base address of GBA Video RAM (96 KiB).
pub const VRAM_BASE: u32 = 0x0600_0000;

/// Size of GBA Video RAM in bytes (96 KiB).
pub const VRAM_SIZE: usize = 96 * 1024;

/// Base address of GBA Object Attribute Memory (1 KiB).
pub const OAM_BASE: u32 = 0x0700_0000;

/// Size of GBA Object Attribute Memory in bytes (1 KiB).
pub const OAM_SIZE: usize = 1024;

/// Base address of GBA I/O MMIO registers.
pub const MMIO_BASE: u32 = 0x0400_0000;

/// Inclusive end address of GBA PPU/DMA/Interrupt I/O MMIO range.
pub const MMIO_END: u32 = 0x0400_03FF;

/// Interrupt Enable (`IE`) MMIO address.
pub const REG_IE: u32 = 0x0400_0200;

/// Interrupt Request (`IF`) MMIO address (write-1-to-clear).
pub const REG_IF: u32 = 0x0400_0202;

/// Interrupt Master Enable (`IME`) MMIO address.
pub const REG_IME: u32 = 0x0400_0208;

/// `IE` / `IF` bit for LCD VBlank IRQ.
pub const IRQ_VBLANK: u16 = 1 << 0;

/// `IE` / `IF` bit for LCD HBlank IRQ.
pub const IRQ_HBLANK: u16 = 1 << 1;

/// `IE` / `IF` bit for LCD VCount Match IRQ.
pub const IRQ_VCOUNT: u16 = 1 << 2;

/// `IE` / `IF` bit for DMA0 completion IRQ.
pub const IRQ_DMA0: u16 = 1 << 8;

/// `IE` / `IF` bit for DMA1 completion IRQ.
pub const IRQ_DMA1: u16 = 1 << 9;

/// `IE` / `IF` bit for DMA2 completion IRQ.
pub const IRQ_DMA2: u16 = 1 << 10;

/// `IE` / `IF` bit for DMA3 completion IRQ.
pub const IRQ_DMA3: u16 = 1 << 11;

/// Number of hardware DMA channels (`DMA0`..=`DMA3`).
pub const DMA_CHANNELS: usize = 4;

/// Number of hardware OAM sprite entries (`128`).
pub const OAM_SPRITE_COUNT: usize = 128;

/// Number of hardware OAM affine matrices (`32`).
pub const OAM_AFFINE_COUNT: usize = 32;

/// Typed errors returned by `sim-gba-ppu-dma` (`CWE-20`, `CWE-400`, `CWE-835`, `CWE-843`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GbaError {
    /// A 16-bit (`addr & 1 != 0`) or 32-bit (`addr & 3 != 0`) MMIO, memory, or DMA access was misaligned (`CWE-843`).
    UnalignedAccess {
        /// Faulting 32-bit address.
        address: u32,
        /// Requested access width in bytes (`2` or `4`), or `0` for invalid width.
        width: usize,
    },
    /// `step_cycles` was `0` or exceeded [`MAX_STEP_CYCLES`] (`CWE-400` / `CWE-835`).
    InvalidStepCycles {
        /// Offending cycle count.
        cycles: u32,
    },
    /// Video mode outside `0..=5`.
    InvalidVideoMode {
        /// Offending mode number.
        mode: u8,
    },
    /// DMA channel index outside `0..=3`.
    InvalidDmaChannel {
        /// Offending channel index.
        channel: usize,
    },
    /// DMA word count exceeded the channel's hardware cap.
    InvalidDmaWordCount {
        /// Channel index.
        channel: usize,
        /// Offending word count.
        count: u32,
    },
    /// Prohibited DMA control configuration (e.g. `SrcCtrl=3` or `DMA0` with `Special` timing).
    InvalidDmaControl {
        /// Channel index.
        channel: usize,
        /// Offending control register value.
        control: u16,
    },
    /// Scanline index (`VCOUNT`) was outside `0..=227`.
    InvalidScanline {
        /// Offending scanline.
        vcount: u16,
    },
    /// Dot index within a scanline was outside `0..=1231`.
    InvalidDot {
        /// Offending dot.
        dot: u16,
    },
    /// Palette index was out of range for the requested bank or table.
    InvalidPaletteIndex {
        /// Offending palette index.
        index: usize,
    },
    /// OAM sprite slot was `>= 128`.
    InvalidOamSlot {
        /// Offending slot.
        slot: usize,
    },
    /// OAM affine matrix slot was `>= 32`.
    InvalidAffineSlot {
        /// Offending affine slot.
        slot: usize,
    },
    /// Target `PixelContainer` or slice did not match `240x160` (`153_600` RGBA8 bytes).
    InvalidFramebufferSize {
        /// Actual width.
        width: u32,
        /// Actual height.
        height: u32,
        /// Actual byte length.
        byte_len: usize,
    },
    /// Address or transfer target was outside mapped GBA memory / bus range.
    BusFault {
        /// Faulting 32-bit address.
        address: u32,
    },
}

impl fmt::Display for GbaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnalignedAccess { address, width } => {
                write!(
                    f,
                    "unaligned {width}-byte access at {address:#010x} (CWE-843)"
                )
            }
            Self::InvalidStepCycles { cycles } => {
                write!(
                    f,
                    "step cycles {cycles} outside 1..={MAX_STEP_CYCLES}"
                )
            }
            Self::InvalidVideoMode { mode } => {
                write!(f, "video mode {mode} is outside 0..=5")
            }
            Self::InvalidDmaChannel { channel } => {
                write!(f, "DMA channel {channel} is outside 0..=3")
            }
            Self::InvalidDmaWordCount { channel, count } => {
                write!(f, "DMA{channel} word count {count} exceeds hardware cap")
            }
            Self::InvalidDmaControl { channel, control } => {
                write!(f, "DMA{channel} prohibited control {control:#06x}")
            }
            Self::InvalidScanline { vcount } => {
                write!(f, "scanline {vcount} is outside 0..228")
            }
            Self::InvalidDot { dot } => {
                write!(f, "scanline dot {dot} is outside 0..1232")
            }
            Self::InvalidPaletteIndex { index } => {
                write!(f, "palette index {index} is out of range")
            }
            Self::InvalidOamSlot { slot } => {
                write!(f, "OAM slot {slot} is outside 0..{OAM_SPRITE_COUNT}")
            }
            Self::InvalidAffineSlot { slot } => {
                write!(f, "OAM affine slot {slot} is outside 0..{OAM_AFFINE_COUNT}")
            }
            Self::InvalidFramebufferSize {
                width,
                height,
                byte_len,
            } => write!(
                f,
                "expected 240x160 RGBA8 ({FRAME_RGBA_BYTES} bytes), got {width}x{height} ({byte_len} bytes)"
            ),
            Self::BusFault { address } => {
                write!(f, "bus fault at address {address:#010x}")
            }
        }
    }
}

impl std::error::Error for GbaError {}

/// GBA LCD video mode (`0..=5`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum VideoModeKind {
    /// Mode 0: 4 text (tiled) backgrounds (BG0..BG3).
    TextMode0 = 0,
    /// Mode 1: 2 text backgrounds (BG0..BG1) + 1 affine background (BG2).
    MixedMode1 = 1,
    /// Mode 2: 2 affine backgrounds (BG2..BG3).
    AffineMode2 = 2,
    /// Mode 3: 240x160 16-bit RGB555 single-buffered bitmap (BG2).
    BitmapRgbMode3 = 3,
    /// Mode 4: 240x160 8-bit paletted double-buffered bitmap (BG2).
    BitmapPalMode4 = 4,
    /// Mode 5: 160x128 16-bit RGB555 double-buffered bitmap (BG2).
    BitmapSmallMode5 = 5,
}

impl VideoModeKind {
    /// Decodes a `DISPCNT` mode value (`0..=5`).
    pub const fn from_bits(mode: u8) -> Result<Self, GbaError> {
        match mode {
            0 => Ok(Self::TextMode0),
            1 => Ok(Self::MixedMode1),
            2 => Ok(Self::AffineMode2),
            3 => Ok(Self::BitmapRgbMode3),
            4 => Ok(Self::BitmapPalMode4),
            5 => Ok(Self::BitmapSmallMode5),
            _ => Err(GbaError::InvalidVideoMode { mode }),
        }
    }
}

/// DMA channel start-timing trigger mode (`DMAxCNT_H` bits 12..=13).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum DmaStartTiming {
    /// Start transfer immediately when enabled.
    Immediate = 0,
    /// Trigger on LCD VBlank start.
    VBlank = 1,
    /// Trigger on LCD HBlank start.
    HBlank = 2,
    /// Channel-specific trigger: Sound FIFO A/B (`DMA1`/`DMA2`) or Video Capture (`DMA3`).
    Special = 3,
}

impl DmaStartTiming {
    /// Decodes a 2-bit DMA start-timing selector (`0..=3`).
    pub const fn from_bits(bits: u16) -> Self {
        match bits & 0x3 {
            0 => Self::Immediate,
            1 => Self::VBlank,
            2 => Self::HBlank,
            _ => Self::Special,
        }
    }
}

/// DMA source/destination address adjustment mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum DmaAddrControl {
    /// Increment after each transfer unit.
    Increment = 0,
    /// Decrement after each transfer unit.
    Decrement = 1,
    /// Keep address fixed.
    Fixed = 2,
    /// Increment during transfer and reload original `DAD` on repeat (destination only).
    IncrementReload = 3,
}

impl DmaAddrControl {
    /// Decodes a 2-bit address control field (`0..=3`).
    pub const fn from_bits(bits: u16) -> Self {
        match bits & 0x3 {
            0 => Self::Increment,
            1 => Self::Decrement,
            2 => Self::Fixed,
            _ => Self::IncrementReload,
        }
    }
}

/// GBA color special effect mode (`BLDCNT` bits 6..=7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum BlendEffect {
    /// No color special effect.
    EffectNone = 0,
    /// Alpha blend between 1st target and 2nd target (`EVA`/`EVB`).
    AlphaBlend = 1,
    /// Brightness increase toward white (`EVY`).
    BrightnessIncrease = 2,
    /// Brightness decrease toward black (`EVY`).
    BrightnessDecrease = 3,
}

impl BlendEffect {
    /// Decodes `BLDCNT` bits 6..=7.
    pub const fn from_bits(bldcnt: u16) -> Self {
        match (bldcnt >> 6) & 0x3 {
            0 => Self::EffectNone,
            1 => Self::AlphaBlend,
            2 => Self::BrightnessIncrease,
            _ => Self::BrightnessDecrease,
        }
    }
}

/// Converts a 5-bit GBA color component (`0..=31`) to 8-bit (`0..=255`).
#[inline]
pub const fn expand_5bit_to_8bit(c5: u16) -> u8 {
    let v = (c5 & 0x1F) as u8;
    (v << 3) | (v >> 2)
}

/// Converts a GBA BGR555 pixel (`xBBBBBGGGGGRRRRR`) to RGBA8 (`[r, g, b, 255]`).
#[inline]
pub const fn rgb555_to_rgba8(rgb555: u16) -> [u8; 4] {
    [
        expand_5bit_to_8bit(rgb555),
        expand_5bit_to_8bit(rgb555 >> 5),
        expand_5bit_to_8bit(rgb555 >> 10),
        255,
    ]
}

/// Packs 8-bit `[r, g, b]` into a GBA 15-bit BGR555 value.
#[inline]
pub const fn rgba8_to_rgb555(r: u8, g: u8, b: u8) -> u16 {
    ((r as u16 >> 3) & 0x1F) | (((g as u16 >> 3) & 0x1F) << 5) | (((b as u16 >> 3) & 0x1F) << 10)
}

/// Sign-extends a 28-bit GBA affine reference point (`BGxX`/`BGxY`) to `i32`.
#[inline]
pub const fn sign_extend_28(raw: u32) -> i32 {
    let masked = raw & 0x0FFF_FFFF;
    if (masked & 0x0800_0000) != 0 {
        (masked | 0xF000_0000) as i32
    } else {
        masked as i32
    }
}

/// Converts `base + offset` into a saturated 32-bit bus address without overflow/wrapping.
#[inline]
pub const fn saturating_bus_addr(base: u32, offset: usize) -> u32 {
    if offset > (u32::MAX as usize) {
        u32::MAX
    } else {
        base.saturating_add(offset as u32)
    }
}

/// Checks strict `CWE-843` alignment for 1/2/4-byte accesses.
#[inline]
pub const fn check_alignment(address: u32, width: usize) -> Result<(), GbaError> {
    match width {
        1 => Ok(()),
        2 if (address & 1) == 0 => Ok(()),
        4 if (address & 3) == 0 => Ok(()),
        _ => Err(GbaError::UnalignedAccess { address, width }),
    }
}

/// Checks strict `CWE-843` alignment for a `usize` offset relative to `base`,
/// saturating the fault address on overflow.
#[inline]
pub const fn check_offset_alignment(
    base: u32,
    offset: usize,
    width: usize,
) -> Result<(), GbaError> {
    let ok = match width {
        1 => true,
        2 => (offset & 1) == 0,
        4 => (offset & 3) == 0,
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err(GbaError::UnalignedAccess {
            address: saturating_bus_addr(base, offset),
            width,
        })
    }
}

/// Reads a little-endian `u16` from `mem` at aligned `offset`.
#[inline]
pub fn read_le_u16(mem: &[u8], offset: usize) -> Result<u16, GbaError> {
    if offset.checked_add(2).is_none_or(|end| end > mem.len()) {
        return Err(GbaError::BusFault {
            address: saturating_bus_addr(0, offset),
        });
    }
    Ok(u16::from_le_bytes([mem[offset], mem[offset + 1]]))
}

/// Writes a little-endian `u16` into `mem` at `offset`.
#[inline]
pub fn write_le_u16(mem: &mut [u8], offset: usize, value: u16) -> Result<(), GbaError> {
    if offset.checked_add(2).is_none_or(|end| end > mem.len()) {
        return Err(GbaError::BusFault {
            address: saturating_bus_addr(0, offset),
        });
    }
    let bytes = value.to_le_bytes();
    mem[offset] = bytes[0];
    mem[offset + 1] = bytes[1];
    Ok(())
}

/// Reads a little-endian `u32` from `mem` at `offset`.
#[inline]
pub fn read_le_u32(mem: &[u8], offset: usize) -> Result<u32, GbaError> {
    if offset.checked_add(4).is_none_or(|end| end > mem.len()) {
        return Err(GbaError::BusFault {
            address: saturating_bus_addr(0, offset),
        });
    }
    Ok(u32::from_le_bytes([
        mem[offset],
        mem[offset + 1],
        mem[offset + 2],
        mem[offset + 3],
    ]))
}

/// Writes a little-endian `u32` into `mem` at `offset`.
#[inline]
pub fn write_le_u32(mem: &mut [u8], offset: usize, value: u32) -> Result<(), GbaError> {
    if offset.checked_add(4).is_none_or(|end| end > mem.len()) {
        return Err(GbaError::BusFault {
            address: saturating_bus_addr(0, offset),
        });
    }
    let bytes = value.to_le_bytes();
    mem[offset] = bytes[0];
    mem[offset + 1] = bytes[1];
    mem[offset + 2] = bytes[2];
    mem[offset + 3] = bytes[3];
    Ok(())
}
