# Changelog

## [0.1.0] — Initial Playable Shell 6 (`play-gameboy`)

### Added
- Standalone `[workspace]` package (`Cargo.toml`, `Cargo.lock`, `BUILD`, `BUILD_linux`, `BUILD_windows`, `required_capabilities.json`, `README.md`, `CHANGELOG.md`) using only local path dependencies (`sim-gameboy-ppu`, `sim-gameboy-apu-mbc`, `pixel-container`, `audio-mixer-realtime`, `window-core`, `window-cadence-input`, `coding_adventures_sha256`).
- Zero-allocation SM83 (LR35902) CPU core (`src/sm83.rs`) driving `GameBoyConsoleBus` directly with `$FF00` Joypad P1 matrix overlay, `EI` delay, `HALT` wakeup, and `$0040`/`$0048`/`$0050`/`$0060` interrupt vectors.
- Three clean-room built-in DMG demo ROMs (`src/demo_roms.rs`) assembled from real SM83 machine code with valid DMG headers and checksums: `testcard` (`ROM-ONLY`), `sprite-mover` (`MBC1`), and `stat-raster` (`MBC5`).
- Fail-closed CLI (`src/cli.rs`) with `--rom`, `--gb`, `--demo`, `--mode`, `--frames`, `--sample-rate`, `--width`, `--height`, `--palette`, `--scripted`, `--record-stream`, `--replay-stream`, `--audio-meter`, `-h`/`--help`, `-V`/`--version`, non-UTF-8 `args_os` handling (exit `2`), and `BrokenPipe` handling (exit `0`).
- Compact `GbShellHost` (`src/host.rs`, `size_of <= 8 KiB`) with zero per-frame heap allocations, atomic `step_with_window_events`, `WCIS` v1 record/replay (`<= 4 MiB`), and cross-platform `SoftwareWindowBackend` for `--mode window`.
- Framebuffer renderer (`src/renderer.rs`) using `ppu_blit_to_container`, SHA-256 RGBA digests, luminance ASCII downsampling, sanitized 1-row HUD strip, and `--audio-meter` output across all modes.
- Integration (`tests/integration.rs`) and hostile-input (`tests/hostile_inputs.rs`, including 500-case fuzz campaign) test suites.
