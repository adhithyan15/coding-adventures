# Changelog

All notable changes to `sim-gameboy-ppu` will be documented in this file.

## [0.1.0] - 2026-11-28

### Added
- Initial `GAME28a` (`sim-gameboy-ppu`) implementation and `code/specs/sim-gameboy-ppu.warrant` specification.
- Compact `GameBoyPpu` (`size_of <= 8192`, boxed 8 KiB VRAM & `160x144` shade buffer, zero-alloc in-place `ppu_hard_reset`).
- Modes 0–3 scanline timing (70,224 T-cycles/frame), `$FF40`–`$FF4B` MMIO, edge-triggered STAT IRQ blocking, VBlank IRQ, LCD-off reset/blanking, and VRAM/OAM mode-locking.
- Background (`$9800`/`$9C00`, `$8000`/`$8800`), Window with internal line counter, 40-sprite OAM with 10-sprite scanline limit, 8x8/8x16 sprites, X-coordinate + OAM priority, `$FF46` OAM DMA, and `palette-indexed` (`BitDepth::Bpp2`) blitting into `PixelContainer(160, 144)`.
- Zero-alloc `bridge_cpu` adapter for `z80-simulator` MMIO, OAM DMA, and `VBlank` (`$0040`) / `STAT` (`$0048`) interrupt vectors.
- Top-level Warrant entry points (`validate_step_budget`, `validate_ppu_timing`, `compute_mode3_dots`, `advance_scanline_ly`, `window_triggers_on_line`), `conformance`, `hostile_inputs` (incl. 2,000-case fuzz), `microbenchmarks`, and `runtime_capability` suites.
