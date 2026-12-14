# Changelog

All notable changes to `play-flash` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - Unreleased

### Added
- Initial standalone `play-flash` workspace (`Cargo.toml` + `Cargo.lock`) with
  zero third-party dependencies, `BUILD`/`BUILD_linux`/`BUILD_windows`, and
  `required_capabilities.json`.
- Hardened CLI parser (`src/cli.rs`) supporting `--movie`, `--swf` (`<= 16 MiB`
  via `Read::take`), `--demo`, `--verify-corpus`, `--mode <ascii|headless|window>`,
  `--frames <1..=1024>`, `--fps <1..=240>`, `--width <16..=160>`,
  `--height <8..=64>`, `--scripted <cmds>`, `--record-stream`, `--replay-stream`
  (`<= 4 MiB` `UI11b` `WCIS` streams), `--audio-meter`, and `args_os()` UTF-8
  validation (exit code `2`) plus `BrokenPipe`-safe output (exit code `0`).
- Depth-bounded (`<= 64`, CWE-400) `lower_flash_scene_to_ascii_scene` renderer
  (`src/renderer.rs`) lowering Flash vector/group/clip/layer/path/text scenes
  into `Rect` + `Text` instructions for `paint_vm_ascii::render`, with HUD
  status strip and mono PCM16 peak/RMS audio meter formatting.
- Compact, atomic `FlashShellHost` (`size_of::<FlashShellHost>() <= 8 KiB`) in
  `src/host.rs` uniting `FlashPlayer`, `FrameCadenceScheduler`,
  `InputStreamRecorder`, `PcmRingBuffer<4096>`, `window-core` session hosting,
  and CWE-78 / CWE-94 `fscommand` / `url` security audit dispatch.
- Injectable `run_with_io` library entrypoint (`src/lib.rs`) and thin
  `src/main.rs` binary wrapper, enforcing `#![forbid(unsafe_code)]` and
  `#![deny(missing_docs)]`.
- Integration suite (`tests/integration.rs`) and hostile-input + 500-case fuzz
  suite (`tests/hostile_inputs.rs`).
