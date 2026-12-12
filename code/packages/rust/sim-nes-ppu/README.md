# sim-nes-ppu

Cycle-accurate Ricoh 2C02 NES Picture Processing Unit (PPU) simulator (`GAME27a`) with Loopy scrolling, 64-sprite OAM, pixel-accurate Sprite 0 hit, CHR A12 rising-edge tracking for `GAME27b` MMC3 scanline IRQs, and a `mos6502-simulator` (`07j`) CPU bridge.

## Architecture

- **Pure Tier 0 Core (`"capabilities": []`, `PureCapabilities`, `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`)**:
  - `Ppu2C02`: Zero-heap-allocation cycle-accurate Ricoh 2C02 PPU state machine.
  - **NTSC Frame Geometry**: 262 scanlines (`0..=239` visible, `240` post-render, `241..=260` VBlank, `261` pre-render), 341 dots/scanline (`0..=340`), odd-frame cycle skip (`261:339 -> 0:0` when rendering is enabled).
  - **VBlank & Edge-Triggered NMI**: `PPUSTATUS.vblank` raised at scanline `241` dot `1`, cleared along with `sprite_0_hit` and `sprite_overflow` at scanline `261` dot `1`; `$2002` dot `0`/`1` race suppression; NMI edge detection on `PPUCTRL.nmi_enable && vblank` `false -> true`.
  - **Loopy Scrolling & MMIO (`$2000`–`$2007`, `$4014`)**: 15-bit `v` and `t`, 3-bit `fine_x`, write latch `w`, `$2007` 1-byte delayed read buffer (immediate for `$3F00`–`$3FFF` with underlying nametable refresh), `$2004` attribute bits 2–4 masking (`0xE3`), open-bus dynamic latch decay, and `$4014` OAM DMA (`513`/`514` stall cycles).
  - **VRAM Mirroring, Palette RAM & CHR A12 Hook**: `Horizontal`, `Vertical`, `SingleScreenLower`, `SingleScreenUpper`, and `FourScreen` CIRAM mirroring; 32-byte palette RAM with backdrop aliasing (`$3F10/$14/$18/$1C` -> `$3F00/$04/$08/$0C`), greyscale & RGB emphasis tinting, 64-entry 2C02 NTSC master table via `palette-indexed` -> caller-owned `PixelContainer` (`256x240`), and `ChrBus` with `on_a12_rising_edge(ppu_dot_total)`.
  - **64-Sprite OAM & Sprite 0 Hit**: Secondary OAM evaluation (8 sprites/scanline + `SPRITE_OVERFLOW`), `8x8` & `8x16` sprites, H/V flip, BG/FG priority, and pixel-accurate Sprite 0 hit (`x < 255`, left-8px mask aware).
  - **`bridge_6502` Adapter**: Connects `Mos6502Simulator` for MMIO `$2000`–`$3FFF`, `$4014` page DMA from `sim.mem`, and `$FFFA/$FFFB` NMI dispatch.

## Usage

```rust
use sim_nes_ppu::{FlatChrRam, MirroringMode, PixelContainer, Ppu2C02};

let mut ppu = Ppu2C02::new_ppu(MirroringMode::Horizontal);
let mut chr = FlatChrRam::new_chr_ram();
ppu.ppu_mmio_write(0x2001, 0x1E, &mut chr);
let report = ppu.ppu_step_frame(&mut chr).unwrap();
assert_eq!(report.frames_completed, 1);

let mut frame = PixelContainer::new(256, 240);
ppu.ppu_blit_to_container(&mut frame).unwrap();
```
