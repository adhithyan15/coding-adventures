# Changelog

All notable changes to the `audio-mastering-fx` crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-23

### Added
- Initial pure, `#![forbid(unsafe_code)]`, zero-ambient-capability implementation of `AUD05`.
- Implemented `MultibandCompressor` with Jury/pole-checked (`|p| < 1.0`) 4-band phase-aligned Linkwitz-Riley (LR4) 3-crossover network, independent per-band compressors (`ratio in [1.0, 20.0]`, `solo`, `bypass`), and master true-peak safety limiter (`daw_eq_dynamics::LookaheadLimiter`).
- Implemented `GraphicEq` (31-band ISO 1/3-octave DFII-T peaking biquads, `[-18.0, +18.0] dB`, Nyquist guard `0.45 * sr`) and `MatchEq` (smoothed 31-band FFT spectral difference fitting via `dsp-fft`).
- Implemented `MidSideImager` (exact `M = (L+R)*0.5`, `S = (L-R)*0.5`, `width in [0.0, 2.0]`, optional LR4 mono-bass crossover, bit-clean unity reconstruction) and `AutoDuck` (sidechain attack/hold/release envelope follower, `duck_db in [0.0, 48.0]`).
- Implemented `ConvolutionReverb` (Uniformly Partitioned FFT Overlap-Save via `dsp-fft::rfft_scalar` / `irfft_scalar`, `MAX_IR_SAMPLES = 960_000`, `MAX_PARTITIONS = 512`, `block_size in [64, 4096]`, `wet_dry in [0.0, 1.0]`, `ir_gain_norm`).
- Added Zero-CVE hardening (`MAX_CHANNELS = 16`, `MAX_INPUT_FRAMES = 1_048_576`, `MAX_SAMPLE_AMPLITUDE = 1.0e6`, `MAX_WORK_BUDGET = 268_435_456`, FTZ `1e-30`, zero recursion, checked arithmetic, `ZeroDivision` guards, atomic error rollback) with `tests/test_hostile_inputs.rs` and `tests/test_pbt.rs`.
