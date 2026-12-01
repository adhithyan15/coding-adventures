# Changelog

All notable changes to the `sim-nes-apu-mappers` crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## 0.1.0 — 2026-11-29

### Added
- Initial release of `sim-nes-apu-mappers` (`GAME27b`): Ricoh 2A03 NES APU simulator, hardened iNES loader, NROM/MMC1/MMC3 cartridge mappers, and integrated `NesConsoleBus`.
- Pure Tier 0 core (`"capabilities": []`, `PureCapabilities`, `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`) depending on `sim-nes-ppu`, `pcm-audio`, `audio-mixer-realtime`, and `mos6502-simulator`.
- Ricoh 2A03 APU (`$4000`–`$4017`) with Pulse 1 & 2 (4 duties, 11-bit timer, length, envelope, sweep with Pulse 1 one's-complement vs Pulse 2 two's-complement negate quirk), Triangle (32-step DAC, 7-bit linear counter, length), Noise (15-bit LFSR seeded `1`, bit-1/bit-6 mode, 16-entry NTSC period table), DMC (`$4010`–`$4013`, 7-bit DAC, `$FFFF -> $8000` wrap via bounded `DmcMemoryReader`), `$4015` status, `$4017` 4-step/5-step frame counter, zero-guarded non-linear mixer, and zero-alloc deterministic downsampling (`8_000..=192_000` Hz).
- Hardened iNES (`NES\x1a`) loader with checked length arithmetic, optional 512-byte trainer handling, CWE-400 caps, and `NROM` (0) / `MMC1` (1) / `MMC3` (4) mappers wired to `sim-nes-ppu::ChrBus` + PPU A12 rising-edge scanline IRQ.
- Integrated `NesConsoleBus` connecting `Ppu2C02`, `Apu2A03`, `Cartridge`, 2 KiB CPU RAM, and `mos6502-simulator` bridge with NMI/IRQ/OAM-DMA/DMC-DMA routing and compact boxed storage (`size_of <= 8 KiB`).
- Formal Warrant contract (`code/specs/sim-nes-apu-mappers.warrant`), conformance suite (`tests/conformance.rs`), hostile-input & 2,000-case fuzz suite (`tests/hostile_inputs.rs`), `VER07` zero-alloc microbenchmarks (`tests/microbenchmarks.rs`), `VER08b` runtime capability gate (`tests/runtime_capability.rs`), `effect_certificate.json`, and 26-CWE `assurance_report.json`.
