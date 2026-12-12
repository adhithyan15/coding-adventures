# Changelog

All notable changes to the `sim-nes-ppu` crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## 0.1.0 — 2026-11-29

### Added
- Initial release of `sim-nes-ppu` (`GAME27a`): cycle-accurate Ricoh 2C02 NES Picture Processing Unit simulator.
- Pure Tier 0 core (`"capabilities": []`, `PureCapabilities`, `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`) depending on `palette-indexed`, `pixel-container`, and `mos6502-simulator`.
- NTSC frame timing (262 scanlines, 341 dots/scanline, odd-frame `339 -> 0` cycle skip), VBlank flag and edge-triggered NMI with `$2002` dot `0`/`1` race suppression.
- Full Loopy scrolling (`v`, `t`, `fine_x`, `w`), MMIO `$2000`–`$2007` (mirrored `$2000`–`$3FFF`), `$2007` 1-byte delayed read buffer, `$2004` attribute masking, open-bus decay, and `$4014` OAM DMA (`513`/`514` stall cycles).
- 2 KiB / 4 KiB CIRAM mirroring (`Horizontal`, `Vertical`, `SingleScreenLower`, `SingleScreenUpper`, `FourScreen`), 32-byte palette RAM with backdrop aliasing, greyscale & RGB emphasis tinting, 64-entry 2C02 master palette via `palette-indexed` blitting into `PixelContainer` (`256x240`), and `ChrBus` with A12 rising-edge hook for `GAME27b` MMC3 scanline IRQs.
- 64-sprite primary OAM, 32-byte secondary OAM (8/scanline + `SPRITE_OVERFLOW`), `8x8` and `8x16` sprites, H/V flip, BG/FG priority, and pixel-accurate Sprite 0 hit.
- Separate `bridge_6502` module for `Mos6502Simulator` MMIO sync, `$4014` page DMA, and `$FFFA/$FFFB` NMI dispatch.
- Formal verification Warrant contract (`code/specs/sim-nes-ppu.warrant`), conformance tests, hostile-input & 2,000-case fuzz suite (`tests/hostile_inputs.rs`), `VER07` zero-alloc microbenchmarks (`tests/microbenchmarks.rs`), `VER08b` runtime capability gate (`tests/runtime_capability.rs`), `effect_certificate.json`, and 26-CWE `assurance_report.json`.
