# Changelog

All notable changes to `coding-adventures-daw-eq-dynamics` will be documented in this file.

## [Unreleased]

### Changed

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

## [0.1.0] - 2026-11-29

### Added
- Pure Python parity port of `DAW05` (`daw-eq-dynamics`).
- `ParametricEq` with 8 bands, `EqBandType` (7 shapes), `EqTopology` (`ZdfSvf`, `BiquadDf2t`), and Jury + pole-radius stability verification.
- `Compressor` with `DetectionMode` (`Peak`, `Rms`), C1-continuous soft knee, external sidechain, and bounded lookahead.
- `LookaheadLimiter` with monotonic sliding-window minimum and closed-form 4x polyphase true-peak ceiling clamping.
- `NoiseGate` with `GateState` (`Closed`, `Open`, `Hold`), hysteresis, hold timer, and attenuation floor.
- `LoudnessMeter` with ITU-R BS.1770-4 K-weighting, momentary/short-term/integrated gated LUFS, RMS, and 4x polyphase true-peak.
- `daw-eq-dynamics.warrant`, `required_capabilities.json` (`[]`), hostile-input tests, unit/parity tests, and SplitMix64 PBT suite.
