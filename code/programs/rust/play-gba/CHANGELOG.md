# Changelog

All notable changes to `play-gba` will be documented in this file.

## [0.1.0] - 2026-12-14

### Added

- Playable Shell 7 (`play-gba`) standalone workspace integrating `sim-gba-ppu-dma`
  (`GAME29a`), `sim-gba-audio-timer` (`GAME29b`), `arm7tdmi-simulator`,
  `pixel-container`, `audio-mixer-realtime`, `window-core`,
  `window-cadence-input` (`UI11b`), and `coding_adventures_sha256`.
- Zero-allocation 32-bit GBA bus + ARM7TDMI (ARM & Thumb) CPU core with BIOS IRQ
  trampoline (`0x0000_0018` -> `[0x0300_7FFC]`), `SWI` HLE helpers (`0x00`, `0x02`,
  `0x04`, `0x05`, `0x06`, `0x0B`, `0x0C`), active-low 10-bit `KEYINPUT`
  (`$0400_0130`), EWRAM/IWRAM/SRAM/PRAM/VRAM/OAM/MMIO mapping, and `GbaMemoryBus`
  DMA0-3 bridge.
- Three built-in clean-room ARM7TDMI GBA demo ROMs (`mode3-bars`, `sprite-mover`,
  `dma-directsound`) with valid 192-byte GBA ROM headers and complement checksums.
- Hardened CLI (`--rom`, `--gba <= 32 MiB`, `--demo`, `--mode ascii|headless|window`,
  `--frames`, `--sample-rate`, `--width`, `--height`, `--scripted`,
  `--record-stream`/`--replay-stream` `WCIS <= 4 MiB`, `--audio-meter`),
  `BrokenPipe` exit `0`, non-UTF-8 `argv` exit `2`, ANSI/control-byte HUD
  sanitization, and atomic `WindowEvent` batch validation.
- Integration, hostile-input (500-case fuzz campaign), and zero-allocation
  (`tests/no_alloc.rs`) verification suites.
