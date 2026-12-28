# Changelog

All notable changes to `coding-adventures-synth-physical-granular` will be documented in this file.

## Unreleased

### Changed
- Ported the test suite off `pytest` / `pytest-cov` onto the zero-dependency `coding_adventures_test_bootstrap` TAP v14 harness: every module under `tests/` now runs standalone and `tests/run_tests.py` registers all of them into one deterministic `Suite`. All 22 tests are preserved with identical assertions.
- `pytest.raises` became the shared `raises(...)` (`match=` text is a substring test; no test relied on regex metacharacters) and test collection became `register_namespace`, both imported from `coding_adventures_test_bootstrap` (no per-package helper copies).
- `BUILD` / `BUILD_windows` now run `tests/run_tests.py` with `PYTHONPATH` pointing at `../test-bootstrap/src`; removed `pytest`, `pytest-cov` and `[tool.pytest.ini_options]` (the former `--cov-fail-under=95` gate is no longer enforced by the build).

## [0.1.0] - 2026-11-29

### Added
- Pure Python parity port of `SYN03` (`synth-physical-granular`).
- `KarplusStrongString` and `BidirectionalWaveguide` with Thiran allpass and cubic Lagrange fractional delay tuning, bridge lowpass damping, pick-position comb filtering, continuous *meend* glides, and Lyapunov `total_energy_sq()`.
- `ModalResonator` supporting up to `MAX_MODES = 64` damped 2-pole conjugate modes with strict per-sample decay and FTZ (`1.0e-30`).
- `GranularSynth` supporting `MAX_GRAINS = 128`, `MAX_SOURCE_SAMPLES = 16_777_216`, Hann/Tukey/Gaussian windows, Linear/CubicHermite interpolation, deterministic `SplitMix64` jitter, and overlap-normalized stereo rendering.
- `synth-physical-granular.warrant`, `required_capabilities.json` (`[]`), hostile-input tests, and SplitMix64 PBT suite.
