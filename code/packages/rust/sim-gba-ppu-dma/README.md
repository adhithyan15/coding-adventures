# sim-gba-ppu-dma

Pure, zero-ambient-authority (`"capabilities": []`, `PureCapabilities`), `#![forbid(unsafe_code)]`, deterministic Game Boy Advance Video Controller (PPU Modes 0–5) and 4-Channel DMA Controller (`GAME29a`) with a separate zero-allocation `ARM7TDMI` hardware bridge.

## Overview

1. **Compact Stack & Boxed GBA Hardware Memory (`GbaPpu`):**
   - `new_ppu()` heap-allocates 96 KiB VRAM (`0x0600_0000`), 1 KiB PRAM (`0x0500_0000`), 1 KiB OAM (`0x0700_0000`), `240x160` RGB555 framebuffer, and scanline scratch buffers once (`size_of::<GbaPpu>() <= 8 KiB`).
   - `gba_hard_reset(&mut self)` zeroes all state and buffers in place via `.fill(0)` with zero heap allocations.
2. **Exact GBA LCD Timing & MMIO (`0x0400_0000`–`0x0400_005E`):**
   - `240x160` LCD, 228 scanlines (`0..=159` visible, `160..=227` VBlank), 1,232 cycles/scanline (`960` HDraw + `272` HBlank), 280,896 cycles/frame.
   - Bounded `step_cycles` (`1..=1_000_000`, atomic on `Err`).
   - Strict `CWE-843` alignment checks on all 16-bit and 32-bit MMIO/PRAM/VRAM/OAM accesses (`GbaError::UnalignedAccess`).
   - Full register coverage: `DISPCNT`, `DISPSTAT`, `VCOUNT` (read-only), `BG0CNT`–`BG3CNT`, `BGxHOFS`/`VOFS`, BG2/BG3 affine `PA..PD` + 28-bit `X/Y`, `WIN0H`/`WIN1H`/`WIN0V`/`WIN1V`/`WININ`/`WINOUT`, `BLDCNT`/`BLDALPHA`/`BLDY`.
   - Video Modes 0–5, 128 OAM sprites + 32 affine matrices, windowing (`WIN0`/`WIN1`/`OBJWIN`/`OUTSIDE`), alpha blending / brightness fade, and zero-alloc blit into caller-owned `PixelContainer(240, 160)`.
3. **4-Channel DMA Controller (`DmaController`, `0x0400_00B0`–`0x0400_00DF`):**
   - `DMA0`–`DMA3` over explicit `GbaMemoryBus` trait with hardware word-count caps (`0` -> `0x4000` for `DMA0`–`DMA2`, `0x1_0000` for `DMA3`), `Increment`/`Decrement`/`Fixed`/`IncrementReload`, repeat, 16/32-bit alignment checks, `Immediate`/`VBlank`/`HBlank`/`Special` triggers, and `trigger_sound_fifo_dma` hook for `GAME29b`.
4. **ARM7TDMI Bridge (`bridge_arm7::GbaHardware`):**
   - Zero-alloc MMIO/PRAM/VRAM/OAM access, DMA bus glue, `IE`/`IF`/`IME`/`CPSR.I` pending checks, and ARM IRQ vectoring (`0x0000_0018`).

## Verification

```text
cargo test --locked -p sim-gba-ppu-dma -- --nocapture
cargo test --locked -p sim-gba-ppu-dma --release -- --nocapture
cargo clippy --locked -p sim-gba-ppu-dma --all-targets -- -D warnings
cargo test --locked -p coding_adventures_warrant_grammar --test v0_compat
```
