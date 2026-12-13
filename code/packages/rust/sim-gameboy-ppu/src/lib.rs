//! # `sim-gameboy-ppu` (`GAME28a`)
//!
//! Pure Tier 0 Game Boy (LR35902 / DMG) Pixel Processing Unit simulator:
//! - Modes 0–3 scanline timing (`160x144` LCD, 154 scanlines, 456 dots/line, 70,224 T-cycles/frame)
//! - MMIO registers `$FF40`–`$FF4B` (`LCDC`, `STAT`, `SCY`, `SCX`, `LY`, `LYC`, `DMA`, `BGP`, `OBP0`, `OBP1`, `WY`, `WX`)
//! - Edge-triggered `STAT` interrupt blocking & `VBlank` IRQ latching
//! - LCD-off (`LCDC.7 == 0`) reset/blanking & VRAM/OAM mode-locking
//! - Background tilemap (`$9800`/`$9C00`), `$8800`/`$8000` tile data, Window plane with internal line counter
//! - 40-entry OAM, 10-sprite-per-scanline limit, 8x8 & 8x16 sprites, X-coordinate priority, `$FF46` OAM DMA
//! - DMG 4-shade green/grey palette blitting via `palette-indexed` (`BitDepth::Bpp2`) into `PixelContainer(160, 144)`
//! - Separate zero-alloc `bridge_cpu` adapter for `z80-simulator` MMIO, DMA, and `$0040`/`$0048` IRQ vectors

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod bridge_cpu;
/// Generated pure-capability witness module (`PureCapabilities`).
#[allow(dead_code)]
pub mod capabilities;
pub mod palette;
pub mod ppu;

pub use bridge_cpu::{
    bridge_dispatch_interrupt, bridge_oam_dma_from_cpu, bridge_ppu_read, bridge_ppu_write,
    bridge_step_instruction, bridge_sync_ppu_to_cpu, BridgeStepOutcome, GameBoyInterrupt, REG_IE,
    REG_IF, VECTOR_STAT, VECTOR_VBLANK,
};
pub use capabilities::PureCapabilities;
pub use palette::{blit_dmg_shades_to_container, DmgPalettePreset, PACKED_SCANLINE_BYTES};
pub use palette_indexed::{BitDepth, Palette, PixelContainer};
pub use ppu::{
    map_dmg_palette, GameBoyPpu, GameBoyPpuError, PpuMode, PpuStepOutcome, CYCLES_PER_FRAME,
    DMA_TRANSFER_CYCLES, DOTS_PER_SCANLINE, FRAME_PIXEL_COUNT, LCD_HEIGHT, LCD_WIDTH,
    MAX_SPRITES_PER_SCANLINE, MAX_STEP_CYCLES, MODE3_BASE_DOTS, OAM_SEARCH_DOTS, OAM_SIZE,
    OAM_SPRITE_COUNT, SCANLINES_PER_FRAME, SCANLINES_VISIBLE, VRAM_SIZE,
};
pub use z80_simulator::Z80Simulator;

// ---------------------------------------------------------------------------
// Top-level Warrant entry points (`code/specs/sim-gameboy-ppu.warrant`)
// ---------------------------------------------------------------------------

/// Validate a PPU cycle step budget (`cycles <= MAX_STEP_CYCLES`).
///
/// Mirrors `validate_step_budget` in `code/specs/sim-gameboy-ppu.warrant`.
pub fn validate_step_budget(cycles: u64) -> Result<bool, GameBoyPpuError> {
    if cycles <= MAX_STEP_CYCLES {
        Ok(true)
    } else {
        Err(GameBoyPpuError::StepBudgetExceeded {
            requested: cycles,
            limit: MAX_STEP_CYCLES,
        })
    }
}

/// Validate `(ly, dot, mode)` scanline timing invariants.
///
/// Mirrors `validate_ppu_timing` in `code/specs/sim-gameboy-ppu.warrant`.
pub fn validate_ppu_timing(ly: u8, dot: u16, mode: u8) -> Result<bool, GameBoyPpuError> {
    if ly >= SCANLINES_PER_FRAME {
        return Err(GameBoyPpuError::InvalidScanline { ly });
    }
    if dot >= DOTS_PER_SCANLINE {
        return Err(GameBoyPpuError::InvalidDot { dot });
    }
    if mode >= 4 {
        return Err(GameBoyPpuError::InvalidMode { mode });
    }
    if ly >= SCANLINES_VISIBLE && mode != 1 {
        return Err(GameBoyPpuError::InvalidMode { mode });
    }
    if ly < SCANLINES_VISIBLE && mode == 1 {
        return Err(GameBoyPpuError::InvalidMode { mode });
    }
    Ok(true)
}

/// Compute Mode 3 (Pixel Transfer) duration in T-cycles from fine `SCX`, sprite count,
/// and window activity.
///
/// Mirrors `compute_mode3_dots` in `code/specs/sim-gameboy-ppu.warrant`.
pub fn compute_mode3_dots(
    scx_fine: u8,
    sprite_count: u8,
    window_active: bool,
) -> Result<u16, GameBoyPpuError> {
    if scx_fine > 7 {
        return Err(GameBoyPpuError::InvalidFineScroll { scx_fine });
    }
    if usize::from(sprite_count) > MAX_SPRITES_PER_SCANLINE {
        return Err(GameBoyPpuError::TooManySprites {
            count: sprite_count,
        });
    }
    let win_penalty = if window_active { 6u16 } else { 0u16 };
    Ok(MODE3_BASE_DOTS + u16::from(scx_fine) + u16::from(sprite_count) * 6 + win_penalty)
}

/// Advance scanline `LY` by one line, wrapping `153 -> 0`.
///
/// Mirrors `advance_scanline_ly` in `code/specs/sim-gameboy-ppu.warrant`.
pub fn advance_scanline_ly(ly: u8) -> Result<u8, GameBoyPpuError> {
    if ly >= SCANLINES_PER_FRAME {
        return Err(GameBoyPpuError::InvalidScanline { ly });
    }
    if ly == SCANLINES_PER_FRAME - 1 {
        Ok(0)
    } else {
        Ok(ly + 1)
    }
}

/// Determine whether the DMG Window triggers on scanline `ly`.
///
/// Mirrors `window_triggers_on_line` in `code/specs/sim-gameboy-ppu.warrant`.
pub fn window_triggers_on_line(
    lcd_on: bool,
    win_enable: bool,
    ly: u8,
    wy: u8,
    wx: u8,
) -> Result<bool, GameBoyPpuError> {
    if ly >= SCANLINES_PER_FRAME {
        return Err(GameBoyPpuError::InvalidScanline { ly });
    }
    Ok(lcd_on && win_enable && ly < SCANLINES_VISIBLE && wy <= 143 && wx <= 166 && ly >= wy)
}
