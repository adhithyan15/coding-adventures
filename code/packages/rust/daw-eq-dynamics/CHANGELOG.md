# Changelog

All notable changes to the `daw-eq-dynamics` crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-11-29

### Added
- Initial pure, `#![forbid(unsafe_code)]`, zero-dependency implementation of `DAW05`.
- Implemented `ParametricEq` (`MAX_EQ_BANDS = 8`) with `EqBand`, `EqBandType` (`Hpf`, `Lpf`, `Bandpass`, `Notch`, `Peaking`, `LowShelf`, `HighShelf`), and `EqTopology` (`ZdfSvf`, `BiquadDf2t`), pole-radius stability verification (`|p| < 1`), Nyquist guard (`0 < freq_hz < 0.495 * sample_rate_hz`), `Q > 0`, `gain_db in [-36.0, +36.0]`, and FTZ denormal flushing (`1.0e-30`).
- Implemented `Compressor` (`CompressorConfig`, `DetectionMode::Peak | Rms`) with soft knee (`0.0..=48.0 dB`), ratio (`1.0..=100.0`), attack/release ms, makeup gain dB, optional external sidechain, bounded lookahead (`0.0..=50.0 ms`), and multichannel linked detection.
- Implemented `LookaheadLimiter` (`LookaheadLimiterConfig`) with bounded lookahead (`<= 50 ms`), ceiling dB, 4x polyphase lookahead envelope, and closed-form true-peak ceiling enforcement (`post.true_peak <= ceiling_linear + 1e-9`).
- Implemented `NoiseGate` (`NoiseGateConfig`, `GateState`) with threshold, ratio, hysteresis, attack/hold/release, attenuation floor/range dB, optional external sidechain, and linked detection.
- Implemented `LoudnessMeter` (`LoudnessSnapshot`) with ITU-R BS.1770-4 K-weighting (exact 48 kHz + bilinear-warped general sample rates), 400 ms momentary LUFS, 3 s short-term LUFS, O(1)-memory gated integrated LUFS, RMS, and 4x polyphase True-Peak.
- Hardened against CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, and CWE-681 with dedicated `tests/test_hostile_inputs.rs` and `tests/test_pbt.rs` (inline SplitMix64).
