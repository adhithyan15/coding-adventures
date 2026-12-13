# Changelog

## [0.1.0] — Initial Playable Shell 5 (`play-nes`)

### Added
- Standalone `[workspace]` package (`Cargo.toml`, `Cargo.lock`, `BUILD`, `BUILD_linux`, `BUILD_windows`, `required_capabilities.json`, `README.md`, `CHANGELOG.md`) using only local path dependencies (`sim-nes-ppu`, `sim-nes-apu-mappers`, `mos6502-simulator`, `pixel-container`, `audio-mixer-realtime`, `window-core`, `window-cadence-input`, `coding_adventures_sha256`).
- Three clean-room built-in NES demo ROMs (`src/demo_roms.rs`) assembled from real 6502 machine code via `build_ines_rom`: `testcard` (`NROM` 0), `sprite-mover` (`MMC1` 1), and `mmc3-scanline` (`MMC3` 4).
- Fail-closed CLI (`src/cli.rs`) with `--rom`, `--nes`, `--demo`, `--mode`, `--frames`, `--sample-rate`, `--width`, `--height`, `--scripted`, `--record-stream`, `--replay-stream`, `--audio-meter`, `-h`/`--help`, `-V`/`--version`, non-UTF-8 `args_os` handling (exit `2`), and `BrokenPipe` handling (exit `0`).
- Compact `NesShellHost` (`src/host.rs`, `size_of <= 8 KiB`) with bounded per-frame 6502 stepping (`<= 15_000` instructions, zero PPU/APU double-stepping), atomic `step_with_window_events`, `WCIS` v1 record/replay (`<= 4 MiB`), and cross-platform `SoftwareWindowBackend` for `--mode window`.
- Framebuffer renderer (`src/renderer.rs`) using `ppu_blit_to_rgba_slice`, SHA-256 RGBA digests, luminance ASCII downsampling, sanitized 1-row HUD strip, and `--audio-meter` output across all modes.
- Integration (`tests/integration.rs`) and hostile-input (`tests/hostile_inputs.rs`, including 500-case fuzz campaign) test suites.
