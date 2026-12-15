# Changelog

All notable changes to `gba-hardware-bridge` (`GAME26`) are documented in this file.

## [0.1.0] - 2026-11-29

### Added
- Initial pure Tier 2 implementation of `GbaHardwareBridge` (`#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, `"capabilities": []`, `PureCapabilities`).
- Strict `CWE-843` 16-bit and 32-bit alignment checks across MMIO (`0x0400_0000`), PRAM (`0x0500_0000`), VRAM (`0x0600_0000`), OAM (`0x0700_0000`), and unified bus accessors.
- Register decoding for `DISPCNT`, `BG0CNT`–`BG3CNT`, `BGxHOFS`/`VOFS`, `BLDCNT`/`BLDALPHA`/`BLDY`, `KEYINPUT`, `IE`/`IF`/`IME`.
- Zero-allocation dual-realization lowering (`sync_to_pipeline`, `render_frame_into`, `lower_frame_cells_into`) and `PaintScene` lowering (`lower_to_paint_scene`) integrating `tilemap2d`, `sprite-oam`, `palette-indexed`, `paint-batch-tiles`, `paint-palette-blend`, and `pixel-container`.
- Separate `bridge_arm7` adapter linking `arm7tdmi-simulator` with bounded execution (`MAX_BRIDGE_STEPS = 1_000_000`), `KEYINPUT` mirroring, staging sync, and `IE`/`IF`/`IME`/`CPSR_I` IRQ vectoring.
- Formal Warrant spec (`code/specs/gba-hardware-bridge.warrant`) with top-level entry points in `src/lib.rs`, plus `conformance`, `hostile_inputs` (2,000-case fuzz + rollback), `microbenchmarks`, and `runtime_capability` test suites.
