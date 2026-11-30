# Changelog

## [0.1.0] — Initial Playable Shell 2 (`play-arcade`, ITEM-20)

### Added
- Standalone `[workspace]` binary + library (`src/lib.rs`, `src/cli.rs`, `src/render.rs`, `src/host.rs`, `src/main.rs`) with committed `Cargo.lock`, `BUILD`, `BUILD_linux`, `BUILD_windows`, `required_capabilities.json`, and `README.md`.
- Unified `ArcadeHost` controller supporting `ArcadeTitle::{Pong, Breakout, MonsterRpg}` with `--game`, `--seed`, `--hz 60|120|240`, `--frames <= 60000`, `--mode headless|ascii|window`, `--demo`, `--scripted`, `--record-stream`, `--replay-stream`, `--help`/`-h`, and `--version`/`-V`.
- `window_core::WindowEvent` -> `window_cadence_input::InputNormalizer` -> `CadenceScheduler` -> real `game-pong`, `game-breakout`, and `game-monster-rpg` clock-stepped loops, sprite generation, `paint-batch-tiles` `PaintScene` lowering, `paint-vm-ascii` viewport rendering, `PixelContainer` RGBA8 software framebuffer rasterization, `audio-mixer-realtime` + `pcm-audio` mixing, and `WCIS` v1 recording/replay.
- Platform-gated native window integration (`window-win32` on Windows, `window-appkit` on macOS) keeping Linux CI headless-safe.
- Full CLI & DoS hardening (`#589`, `#429`): `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, `args_os()` non-Unicode safety, `BrokenPipe` safety, bounded line/drain I/O (`4 KiB` / `1 MiB`), and bounded interactive retry budget (`1024`).
- Integration (`tests/integration.rs`) and hostile-input (`tests/hostile_inputs.rs`) verification suites covering non-Unicode `argv` spawn, `BrokenPipe`, continuous non-newline floods, retry limits, malformed/oversized `WCIS` streams, framebuffer bounds, and a 500-case seeded fuzz campaign.
