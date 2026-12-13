# `sim-gameboy-ppu` (`GAME28a`)

Pure Tier 0 Game Boy (LR35902 / DMG) Pixel Processing Unit simulator with
cycle-accurate Modes 0–3 scanline timing, STAT/VBlank interrupts, BG/Window/40-sprite
OAM rendering, DMG 4-shade `palette-indexed` blitting, and a zero-allocation
`z80-simulator` MMIO/DMA/IRQ bridge.

## Architecture & Guarantees

- **Pure Tier 0 Core**: `"capabilities": []`, `PureCapabilities`, `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`.
- **Compact Stack Layout (`<= 8 KiB`)**: 8 KiB VRAM and `160x144` framebuffer (`Box<[u8]>`) are boxed once in `GameBoyPpu::new_ppu()`, keeping `size_of::<GameBoyPpu>() <= 8192` and `ppu_hard_reset()` zero-alloc via `.fill(0)`.
- **Frame & Mode Timing**: `160x144` LCD, 154 scanlines (`LY 0..=143` visible, `144..=153` VBlank), 456 T-cycles/scanline, 70,224 T-cycles/frame; Mode 2 (80 dots) -> Mode 3 (172+ dots) -> Mode 0 (HBlank) -> Mode 1 (VBlank).
- **MMIO & Interrupts**: `$FF40`–`$FF4B` (`LCDC`, `STAT`, `SCY`, `SCX`, `LY`, `LYC`, `DMA`, `BGP`, `OBP0`, `OBP1`, `WY`, `WX`), edge-triggered `stat_irq_line` with STAT blocking, LCD-off reset/blanking, and VRAM/OAM mode-locking.
- **Layers & OAM**: BG (`$9800`/`$9C00`), `$8800`/`$8000` tile data, Window plane with internal line counter, 40-entry OAM, 10-sprite/scanline limit, 8x8 & 8x16 sprites, DMG X-coordinate + OAM-index priority, `$FF46` OAM DMA, and `palette-indexed` (`BitDepth::Bpp2`) blitting into `PixelContainer(160, 144)`.
- **Z80 Bridge (`bridge_cpu`)**: Zero-alloc `bridge_ppu_read`, `bridge_ppu_write`, `bridge_oam_dma_from_cpu`, `bridge_sync_ppu_to_cpu`, and `bridge_dispatch_interrupt` (`VBlank` `$0040`, `STAT` `$0048`), plus `bridge_step_instruction`.

## Usage

```rust
use sim_gameboy_ppu::{DmgPalettePreset, GameBoyPpu, PixelContainer, LCD_HEIGHT, LCD_WIDTH};

let mut ppu = GameBoyPpu::new_ppu();
ppu.ppu_step_frame()?;
let mut dst = PixelContainer::new(u32::from(LCD_WIDTH), u32::from(LCD_HEIGHT));
ppu.ppu_blit_to_container(DmgPalettePreset::DmgGreen, &mut dst)?;
# Ok::<(), sim_gameboy_ppu::GameBoyPpuError>(())
```
