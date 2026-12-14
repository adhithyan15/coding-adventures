# Changelog

All notable changes to `sim-gba-ppu-dma` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-11-29

### Added
- Initial implementation of `GAME29a: sim-gba-ppu-dma` pure Tier 0 GBA PPU (`Modes 0-5`, 128 OAM sprites + 32 affine matrices, windowing, alpha/brightness blending) and 4-channel DMA controller (`DMA0`–`DMA3`).
- Compact stack layout (`size_of <= 8 KiB`) with boxed VRAM (`96 KiB`), PRAM (`1 KiB`), OAM (`1 KiB`), `240x160` RGB555 framebuffer, and zero-alloc `gba_hard_reset(&mut self)` via `.fill(0)`.
- Strict `CWE-843` alignment validation (`GbaError::UnalignedAccess`), bounded `step_cycles` (`<= 1_000_000`, atomic on `Err`), `GbaMemoryBus` DMA trait with `trigger_sound_fifo_dma` hook for `GAME29b`, and zero-alloc `PixelContainer(240, 160)` blit.
- Separate `bridge_arm7` adapter (`GbaHardware`) wiring `Arm7TdmiSimulator` memory, MMIO, `IE`/`IF`/`IME`/`CPSR.I`, and IRQ vectoring (`0x0000_0018`).
- Formal verification, testing, and assurance artifacts: `code/specs/sim-gba-ppu-dma.warrant`, `tests/conformance.rs`, `tests/hostile_inputs.rs` (including 2,000-case fuzz campaign), `tests/microbenchmarks.rs`, `tests/runtime_capability.rs`, `effect_certificate.json`, `assurance-profile.json`, and `assurance_report.json`.
