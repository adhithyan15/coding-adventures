# Changelog

## [0.1.0] — Initial Playable Shell 3 (`play-3d`, ITEM-23)

### Added
- Standalone `[workspace]` library (`play_3d`) and three binaries (`play-3d`, `play-labyrinth3d`, `play-flight-sim`) with committed `Cargo.lock`, `BUILD`, `BUILD_linux`, `BUILD_windows`, `required_capabilities.json`, and `README.md`.
- Full deterministic wiring for `game-labyrinth3d` (`RenderMode::Raycast25D` and `RenderMode::Software3D`, bounded Z-buffer + `PixelContainer`, `WCIS` v1 input stream recording/replay, luminance-downsampled 3D ASCII + `paint-vm-ascii` HUD strip).
- Full deterministic wiring for `game-flight-sim` (`sim_init_on_runway` and `sim_init_level_flight`, `terrain-lod` fBm + runway synthesis, `render3d-gpu-bridge` with `default-features = false` software backend, `cockpit-hud-paint` lowered through `paint-vm-ascii` in `--mode ascii`, `WCIS` v1 streams, and hardened `GFDR` v1 black-box recording/replay).
- `window-core` + `UI11b` (`window-cadence-input`) host loop with shadow-stepped atomic `WindowEvent` handling and upfront `CliError::ConflictingModes` / `ShellError::UnsupportedWindowRunMode` guards for `--mode window` combined with `--scripted`, `--replay-stream`, or `--replay-fdr`.
- Platform-gated native window backends (`window-win32` on Windows, `window-appkit` on macOS) keeping Linux CI 100% headless-safe.
- Security & CLI hardening: `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, `args_os()` non-UTF-8 handling, `BrokenPipe`-safe `Write`, bounded line/drain/retry/event/frame/file limits, and heap-boxed large session/scratch/framebuffer state (`size_of::<ShellHost>() <= 8 KiB`).
- Integration (`tests/integration.rs`) and hostile-input (`tests/hostile_inputs.rs`) verification suites including non-UTF-8 `argv` child spawns, `BrokenPipe` child spawns, stream flood tests, oversized `WCIS`/`GFDR` rejection, mixed `CloseRequested + NaN` atomicity checks, and a 500-case seeded fuzz campaign.
