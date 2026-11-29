//! # `sim-gba-ppu-dma` (`GAME29a`)
//!
//! Pure Tier 0 (`"capabilities": []`, `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`)
//! deterministic simulation of the Game Boy Advance Picture Processing Unit (PPU)
//! and 4-Channel DMA Controller mapped to `0x0400_0000`, with a separate zero-allocation
//! `ARM7TDMI` adapter ([`bridge_arm7`]).
//!
//! ## Architecture
//!
//! ```text
//!   PPU Registers (0x0400_0000..=0x0400_005E)
//!     DISPCNT / DISPSTAT / VCOUNT / BG0CNT..BG3CNT / BGxHOFS,VOFS
//!     BG2/BG3 Affine (PA..PD, X/Y) / WIN0..WINOUT / BLDCNT,BLDALPHA,BLDY
//!         │
//!         ▼
//!   [ GbaPpu ] ── 240x160 LCD, 228 lines (0..=159 visible, 160..=227 VBlank)
//!         │       1,232 cycles/line (960 HDraw + 272 HBlank) = 280,896/frame
//!         │       Modes 0-5, 128 OAM sprites + 32 affine matrices, windows, blend
//!         ▼
//!   PixelContainer(240, 160) (153,600 RGBA8 bytes < 1 MiB, zero-alloc blit)
//!
//!   DMA0..DMA3 (0x0400_00B0..=0x0400_00DF)
//!         │
//!         ▼
//!   [ DmaController ] ── GbaMemoryBus (strict CWE-843 16/32-bit alignment,
//!                        word-count caps 0x4000 / 0x10000, Sound FIFO hook)
//! ```
//!
//! ## Security & Memory Model
//!
//! * **Pure Tier 0:** Zero ambient authority (`"capabilities": []`, [`PureCapabilities`]).
//! * **Compact Stack (`<= 8 KiB`):** 96 KiB VRAM, 1 KiB PRAM, 1 KiB OAM, and `240x160`
//!   framebuffer are boxed once in [`GbaPpu::new_ppu`]; [`GbaPpu::gba_hard_reset`] zeroes
//!   in place via `.fill(0)` with zero heap allocations.
//! * **Strict `CWE-843` Alignment:** Unaligned 16-bit and 32-bit MMIO/PRAM/VRAM/OAM/DMA
//!   accesses are rejected with [`GbaError::UnalignedAccess`].
//! * **Bounded Step & DMA Caps (`CWE-400`/`CWE-835`):** `step_cycles` is capped at
//!   [`MAX_STEP_CYCLES`] (`1_000_000`) and is atomic on `Err`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod bridge_arm7;
/// Generated capability verification witness module (`VER08a`).
pub mod capabilities;
pub mod dma;
pub mod ppu;
pub mod registers;
pub mod types;

pub use bridge_arm7::{
    Arm7ErrorOrGba, BridgeStepSummary, GbaHardware, InterruptController, ARM_IRQ_VECTOR,
};
pub use capabilities::PureCapabilities;
pub use dma::{
    DmaChannelState, DmaController, DmaRunSummary, GbaMemoryBus, DMA_CHANNEL_STRIDE, DMA_MMIO_BASE,
    DMA_MMIO_END, SOUND_FIFO_DMA_WORDS,
};
pub use paint_palette_blend::BlendMode;
pub use palette_indexed::Palette;
pub use pixel_container::PixelContainer;
pub use ppu::{GbaPpu, PpuStepResult};
pub use registers::{BgControl, PpuRegisters};
pub use sprite_oam::{AffineParams, SpriteShape, SpriteSize};
pub use types::{
    check_alignment, check_offset_alignment, expand_5bit_to_8bit, rgb555_to_rgba8, rgba8_to_rgb555,
    saturating_bus_addr, sign_extend_28, BlendEffect, DmaAddrControl, DmaStartTiming, GbaError,
    VideoModeKind, CYCLES_PER_FRAME, CYCLES_PER_SCANLINE, DMA_CHANNELS, DMA_MAX_WORDS_012,
    DMA_MAX_WORDS_3, FRAME_PIXELS, FRAME_RGBA_BYTES, HBLANK_CYCLES, HDRAW_CYCLES, IRQ_DMA0,
    IRQ_DMA1, IRQ_DMA2, IRQ_DMA3, IRQ_HBLANK, IRQ_VBLANK, IRQ_VCOUNT, LCD_HEIGHT, LCD_WIDTH,
    MAX_STEP_CYCLES, MMIO_BASE, MMIO_END, OAM_AFFINE_COUNT, OAM_BASE, OAM_SIZE, OAM_SPRITE_COUNT,
    PRAM_BASE, PRAM_SIZE, REG_IE, REG_IF, REG_IME, TOTAL_SCANLINES, VISIBLE_SCANLINES, VRAM_BASE,
    VRAM_SIZE,
};

// ---------------------------------------------------------------------------
// Top-level Warrant Contract Operations (`code/specs/sim-gba-ppu-dma.warrant`)
// ---------------------------------------------------------------------------

/// Validates a bounded `step_cycles` argument (`1..=1_000_000`, `CWE-400`/`CWE-835`).
pub const fn validate_step_cycles(cycles: u32) -> Result<bool, GbaError> {
    if cycles >= 1 && cycles <= MAX_STEP_CYCLES {
        Ok(true)
    } else {
        Err(GbaError::InvalidStepCycles { cycles })
    }
}

/// Validates strict `CWE-843` alignment for an 8/16/32-bit MMIO or DMA access.
pub const fn validate_mmio_alignment(addr: u32, width: usize) -> Result<bool, GbaError> {
    match check_alignment(addr, width) {
        Ok(()) => Ok(true),
        Err(err) => Err(err),
    }
}

/// Validates a GBA LCD video mode (`0..=5`, `CWE-20`).
pub const fn validate_video_mode(mode: u8) -> Result<bool, GbaError> {
    if mode <= 5 {
        Ok(true)
    } else {
        Err(GbaError::InvalidVideoMode { mode })
    }
}

/// Validates a GBA scanline (`0..228`) and dot (`0..1232`).
pub const fn validate_scanline_dot(vcount: u16, dot: u16) -> Result<bool, GbaError> {
    if vcount >= TOTAL_SCANLINES {
        Err(GbaError::InvalidScanline { vcount })
    } else if dot >= CYCLES_PER_SCANLINE as u16 {
        Err(GbaError::InvalidDot { dot })
    } else {
        Ok(true)
    }
}

/// Validates and resolves a GBA DMA channel (`0..=3`) word count (`0` -> `0x4000` / `0x10000`).
pub const fn validate_dma_word_count(channel: usize, raw_count: u32) -> Result<u32, GbaError> {
    if channel >= DMA_CHANNELS {
        return Err(GbaError::InvalidDmaChannel { channel });
    }
    let cap = if channel <= 2 {
        DMA_MAX_WORDS_012
    } else {
        DMA_MAX_WORDS_3
    };
    if raw_count == 0 {
        Ok(cap)
    } else if raw_count <= cap {
        Ok(raw_count)
    } else {
        Err(GbaError::InvalidDmaWordCount {
            channel,
            count: raw_count,
        })
    }
}

/// Validates that a `240x160` RGBA8 framebuffer buffer has exact byte length `153_600`.
pub const fn validate_framebuffer_bytes(fb_bytes: usize) -> Result<bool, GbaError> {
    if fb_bytes == FRAME_RGBA_BYTES {
        Ok(true)
    } else {
        Err(GbaError::InvalidFramebufferSize {
            width: LCD_WIDTH as u32,
            height: LCD_HEIGHT as u32,
            byte_len: fb_bytes,
        })
    }
}
