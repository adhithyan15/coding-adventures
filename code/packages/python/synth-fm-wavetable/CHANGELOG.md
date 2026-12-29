# Changelog

All notable changes to `coding-adventures-synth-fm-wavetable` will be documented in this file.

## Unreleased

### Changed
- Ported the test suite off `pytest` / `pytest-cov` onto the zero-dependency `coding_adventures_test_bootstrap` TAP v14 harness: every module under `tests/` now runs standalone and `tests/run_tests.py` registers all of them into one deterministic `Suite`. All 24 tests are preserved with identical assertions.
- `pytest.raises` became the shared `raises(...)` (`match=` text is a substring test; no test relied on regex metacharacters) and test collection became `register_namespace`, both imported from `coding_adventures_test_bootstrap` (no per-package helper copies).
- `BUILD` / `BUILD_windows` now run `tests/run_tests.py` with `PYTHONPATH` pointing at `../test-bootstrap/src`; removed `pytest`, `pytest-cov` and `[tool.pytest.ini_options]` (the former `--cov-fail-under=95` gate is no longer enforced by the build).

## [0.1.0] - 2026-11-29

### Added
- Pure Python parity port of `SYN02` (`synth-fm-wavetable`).
- `OperatorEnvelope` (5-stage DX-style + `adsr()` helper) and `Lfo` (`Sine`, `Triangle`, `Saw`, `Square`) with ultra-short stage lockup prevention and FTZ (`1.0e-30`) hygiene.
- `FmVoice` with all 32 DX7 algorithms (`DX7_TOPOLOGIES`), custom `6x6` `CustomFmRouting` matrix, Ratio/Fixed-Hz tuning, and 2-sample averaged self-feedback.
- `WavetableBank` with iterative radix-2 FFT/IFFT mip-map pyramid, `basic_shapes`, `pwm_sweep`, and `harmonic_morph` presets, plus `WavetableVoiceState` (`MAX_UNISON = 8`, CZ phase distortion, sinusoidal wavefolder, 1-pole spectral tilt).
- `VoiceAllocator` (`Oldest`, `Quietest`, `Lowest`, `Highest`, `MAX_VOICES = 64`) with per-channel MPE isolation and `FmWavetableSynth` with transactional `render_block`.
- `synth-fm-wavetable.warrant`, `required_capabilities.json` (`[]`), unit tests, hostile-input tests, and SplitMix64 PBT suite.
