//! # `sim-nes-ppu` — Cycle-Accurate Ricoh 2C02 NES PPU Simulator (`GAME27a`)
//!
//! Pure Tier 0 (`"capabilities": []`, [`PureCapabilities`], `#![forbid(unsafe_code)]`)
//! cycle-accurate simulation of the Nintendo Entertainment System Ricoh 2C02
//! Picture Processing Unit:
//!
//! - **NTSC Timing & Explicit State (`VER04m`):** 262 scanlines (`0..=239`
//!   visible, `240` post-render, `241..=260` VBlank, `261` pre-render), 341
//!   dots per scanline, odd-frame `339 -> 0` cycle skip, VBlank flag +
//!   edge-triggered NMI with `$2002` dot `0`/`1` race suppression.
//! - **Loopy Scrolling & MMIO (`$2000`–`$2007`, `$4014`):** 15-bit `v`/`t`
//!   registers, 3-bit `fine_x`, write latch `w`, `$2007` 1-byte delayed read
//!   buffer (immediate for palette RAM), `$2004` attribute bits 2–4 masking,
//!   open-bus dynamic latch decay, and `$4014` OAM DMA (`513`/`514` stall
//!   cycles).
//! - **VRAM Mirroring, Palette RAM & CHR A12 Edge Hook:** 2 KiB / 4 KiB CIRAM
//!   (`Horizontal`, `Vertical`, `SingleScreenLower`, `SingleScreenUpper`,
//!   `FourScreen`), 32-byte palette RAM with backdrop aliasing, greyscale and
//!   NTSC RGB emphasis tinting, 64-entry master palette exported via
//!   [`palette_indexed`], blitting into caller-owned [`PixelContainer`]
//!   (`256x240`), and [`ChrBus`] with A12 rising-edge callbacks for `GAME27b`
//!   MMC3 scanline IRQs.
//! - **64-Sprite OAM & Pixel-Accurate Sprite 0 Hit:** Primary + secondary OAM
//!   (8 sprites/scanline + `SPRITE_OVERFLOW`), `8x8` and `8x16` sprites, H/V
//!   flip, BG/FG priority, and left-8px mask-aware Sprite 0 hit.
//! - **Zero-Alloc Core + MOS 6502 Bridge (`VER07`):** Core stepping, MMIO,
//!   OAM DMA, and framebuffer blitting perform zero heap allocations;
//!   [`bridge_6502`] couples [`mos6502_simulator::Mos6502Simulator`] with MMIO,
//!   `$4014` DMA, and `$FFFA/$FFFB` NMI dispatch.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Separate MOS 6502 CPU bridge for MMIO, `$4014` OAM DMA, and NMI dispatch.
pub mod bridge_6502;
/// Generated capability verification witnesses.
pub mod capabilities;
/// Cartridge CHR bus trait (`$0000`–`$1FFF`) and A12 rising-edge tracker.
pub mod chr;
/// 64-entry 2C02 NTSC master palette, backdrop aliasing, and RGB emphasis.
pub mod palette;
/// Core Ricoh 2C02 cycle-accurate PPU state machine and renderer.
pub mod ppu;

pub use capabilities::PureCapabilities;
pub use chr::{ChrBus, FlatChrRam, CHR_WINDOW_SIZE, MMC3_A12_LOW_FILTER_DOTS};
pub use palette::{
    apply_color_emphasis, build_master_palette, mask_palette_address, master_palette_entry,
    MASTER_PALETTE_LEN, PALETTE_RAM_LEN,
};
pub use palette_indexed::{Palette, Rgba8};
pub use pixel_container::PixelContainer;
pub use ppu::{
    MirroringMode, Ppu2C02, PpuError, PpuTimingSnapshot, StepReport, CIRAM_BUFFER_BYTES,
    DOTS_PER_SCANLINE, FRAME_PIXEL_COUNT, FRAME_RGBA_BYTES, MAX_STEP_CPU_CYCLES, MAX_STEP_DOTS,
    OPEN_BUS_DECAY_DOTS, PRERENDER_SCANLINE, PRIMARY_OAM_BYTES, SCANLINES_PER_FRAME, SCREEN_HEIGHT,
    SCREEN_WIDTH, SECONDARY_OAM_BYTES, VBLANK_SCANLINE,
};

/// Validates a PPU dot step budget against [`MAX_STEP_DOTS`], matching
/// `validate_step_budget` in `code/specs/sim-nes-ppu.warrant`.
///
/// # Errors
///
/// Returns [`PpuError::StepBudgetExceeded`] if `dots > MAX_STEP_DOTS`.
pub const fn validate_step_budget(dots: u32) -> Result<bool, PpuError> {
    if dots <= MAX_STEP_DOTS {
        Ok(true)
    } else {
        Err(PpuError::StepBudgetExceeded {
            requested: dots,
            max: MAX_STEP_DOTS,
        })
    }
}

/// Validates an explicit [`PpuTimingSnapshot`] against NTSC 2C02 scanline
/// (`0..262`) and dot (`0..341`) bounds, matching `validate_ppu_state` in
/// `code/specs/sim-nes-ppu.warrant`.
///
/// # Errors
///
/// Returns [`PpuError::InvalidScanlineOrDot`] if `state` is out of range.
pub const fn validate_ppu_state(state: PpuTimingSnapshot) -> Result<bool, PpuError> {
    if state.scanline < SCANLINES_PER_FRAME && state.dot < DOTS_PER_SCANLINE {
        Ok(true)
    } else {
        Err(PpuError::InvalidScanlineOrDot {
            scanline: state.scanline,
            dot: state.dot,
        })
    }
}

/// Advances an explicit [`PpuTimingSnapshot`] by one PPU dot, matching
/// `step_one_dot` in `code/specs/sim-nes-ppu.warrant`.
///
/// # Errors
///
/// Returns [`PpuError::InvalidScanlineOrDot`] if `state` is out of range.
pub const fn step_one_dot(state: PpuTimingSnapshot) -> Result<PpuTimingSnapshot, PpuError> {
    Ppu2C02::ppu_timing_state_step(state)
}

/// Maps a 5-bit palette RAM index (`0..32`) with hardware backdrop aliasing
/// (`$3F10/$3F14/$3F18/$3F1C -> $3F00/$3F04/$3F08/$3F0C`), matching
/// `mask_palette_index` in `code/specs/sim-nes-ppu.warrant`.
///
/// # Errors
///
/// Returns [`PpuError::OutOfBounds`] if `raw_idx >= 32`.
pub const fn mask_palette_index(raw_idx: u32) -> Result<u32, PpuError> {
    if raw_idx as usize >= PALETTE_RAM_LEN {
        Err(PpuError::OutOfBounds {
            index: raw_idx as usize,
            limit: PALETTE_RAM_LEN,
        })
    } else {
        Ok(mask_palette_address(raw_idx as u16) as u32)
    }
}
