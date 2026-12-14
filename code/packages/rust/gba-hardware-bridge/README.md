# gba-hardware-bridge (`GAME26`)

Pure Tier 2 Game Boy Advance hardware bridge (`code/packages/rust/gba-hardware-bridge`) implementing the `GAME00` §1 Principle 4 / §3.1 / §8 dual-realization architecture.

## Overview

`GbaHardwareBridge` maps the GBA hardware bus (`0x0400_0000` MMIO, `0x0500_0000` PRAM, `0x0600_0000` VRAM, and `0x0700_0000` OAM) directly into the repository's native 2D graphics pipeline:

- `tilemap2d` (`GAME21`) for scrolling BG0–BG3 tilemaps (`4bpp` and `8bpp`, `32x32`..`64x64`, wrapping/flipping).
- `sprite-oam` (`GAME22`) for 128-entry OAM hardware sprites and 32 affine matrices (`PA`/`PB`/`PC`/`PD`).
- `palette-indexed` (`GAME20`) for 16x16 and 256-color PRAM banks and `BLDY` brightness fades.
- `paint-palette-blend` (`P2D10`) for deterministic integer alpha blending and indexed scanline blits.
- `paint-batch-tiles` (`P2D09`) and `pixel-container` (`IMG00`) for `PaintScene` lowering and `240x160` RGBA8 raster output (`150 KiB`).
- `bridge_arm7` (`arm7tdmi-simulator` `07ax`) for separate bounded ARM7TDMI execution, 32-bit bus dispatch, `KEYINPUT` mirroring, staging sync, and `IE`/`IF`/`IME`/`CPSR_I` IRQ vectoring.

## Safety & Verification

- `#![forbid(unsafe_code)]` and `#![deny(missing_docs)]`
- Zero ambient capabilities (`"capabilities": []`, `PureCapabilities`)
- Strict `CWE-843` alignment enforcement on all 16-bit and 32-bit MMIO/PRAM/VRAM/OAM accesses
- Compact stack footprint (`size_of::<GbaHardwareBridge>() <= 8192`) with `hard_reset` zeroing in place
- Zero-allocation hot paths (`VER07` `microbenchmarks.rs`, `VER08b` `runtime_capability.rs`)

## Usage

```rust
use gba_hardware_bridge::{
    new_bridge, GBA_HEIGHT, GBA_WIDTH, MMIO_BASE, PRAM_BASE, PixelContainer, REG_DISPCNT,
};

let mut bridge = new_bridge();
bridge.mmio_write16(MMIO_BASE + REG_DISPCNT, 0x0403)?; // Mode 3 + BG2
bridge.pram_write16(PRAM_BASE, 0x0000)?;
bridge.sync_to_pipeline()?;

let mut frame = PixelContainer::new(GBA_WIDTH, GBA_HEIGHT);
bridge.render_frame_into(&mut frame)?;
# Ok::<(), gba_hardware_bridge::GbaBridgeError>(())
```
