# Changelog

All notable changes to `coding-adventures-daw-time-fx` will be documented in this file.

## [Unreleased]

### Changed

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

## [0.1.0] - 2026-11-29

### Added
- Pure Python port of DAW06 (`daw-time-fx`) mirroring the Rust reference crate.
- Added `TapeDelay`, `TapeDelayConfig`, and `DelayMode` (`STEREO`, `PING_PONG`) with cubic Hermite interpolation, wow/flutter LFO, 1-pole damping, `tanh` saturation, `with_max_delay`, `set_config`, and `total_energy_sq`.
- Added `Chorus` and `ChorusConfig` with up to 8 phase-spread voices and overflow-safe averaging.
- Added `ThroughZeroFlanger` and `ThroughZeroFlangerConfig` with dual reference/modulated lines and `current_relative_delay_samples`.
- Added `Phaser` and `PhaserConfig` with up to 16 cascaded 1st-order bilinear all-pass stages and exponential LFO sweep below Nyquist.
- Added `FdnReverb`, `FdnReverbConfig`, and `FdnMatrix` (`HADAMARD`, `HOUSEHOLDER`) with 8 mutually prime delay lengths and `tank_energy`.
- Added `TimeFxError`, FTZ (`1.0e-30` and `-0.0` -> `+0.0`), strict `bool` rejection, `OverflowError` guards for huge ints, and transactional `process_block` atomicity.
- Added hostile input tests (`tests/test_hostile_inputs.py`), SplitMix64 PBT suite (`tests/test_pbt.py`), and unit/parity tests (`tests/test_daw_time_fx.py`).
