# Changelog

All notable changes to `window-cadence-input` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-11-29

### Added
- Initial implementation of `UI11b: window-cadence-input` pure deterministic frame cadence scheduler, sub-millisecond input normalizer, and hardened binary input stream recorder.
- `CadenceScheduler`, `CadenceConfig`, `RefreshRate::{Hz60, Hz120, Hz240, CustomHz(u16)}` (`1..=1000` Hz), vsync phase-lock, bounded catch-up (`max_catchup_ticks <= 1024`), and `FramePacingStats` telemetry backed by `game-clock` (`GAME10`).
- `DeadzoneConfig` (axial + radial deadzones in `[0.0, 0.95]`, pure-arithmetic cubic sensitivity curve `[0.0, 1.0]`, zero `libm`), `RawInputSample` (keyboard, pointer, gamepad `i16`/`f64`), and zero-allocation `InputNormalizer` reducing batches through `game_input_frame::reduce_frame` into `GameInputFrame` / `ActionFrame`.
- Pre-allocated `InputStreamRecorder` (`<= MAX_STREAM_FRAMES = 65_536`), hardened `WCIS` v1 binary codec (`encode_stream_into`, `decode_stream_into`, `decode_stream_from_bytes` with magic, version, reserved byte checks, exact length validation, FNV-1a checksum, and full scalar/monotonic validation), and `replay_stream_verify`.
- Verification suites: `tests/conformance.rs`, `tests/hostile_inputs.rs` (`#![forbid(unsafe_code)]`, atomic rollback assertions, and seeded 2,000-case hostile fuzz campaign), `tests/microbenchmarks.rs` (`CountingAllocator` zero-alloc TAP 14), and `tests/runtime_capability.rs` (`VER08b` compact `< 1 MiB` Phase A setup).
- Formal verification & assurance artifacts: `code/specs/window-cadence-input.warrant`, `required_capabilities.json`, `src/capabilities.rs`, `effect_certificate.json`, `assurance-profile.json`, and `assurance_report.json`.
