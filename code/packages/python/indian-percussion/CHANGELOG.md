# Changelog

All notable changes to `coding-adventures-indian-percussion` will be documented in this file.

## Unreleased

### Changed
- Ported the test suite off `pytest` / `pytest-cov` onto the zero-dependency `coding_adventures_test_bootstrap` TAP v14 harness: every module under `tests/` now runs standalone and `tests/run_tests.py` registers all of them into one deterministic `Suite`. All 19 tests are preserved with identical assertions.
- `pytest.raises` became the shared `raises(...)` (`match=` text is a substring test; no test relied on regex metacharacters) and test collection became `register_namespace`, both imported from `coding_adventures_test_bootstrap` (no per-package helper copies).
- `BUILD` / `BUILD_windows` now run `tests/run_tests.py` with `PYTHONPATH` pointing at `../test-bootstrap/src`; removed `pytest`, `pytest-cov` and `[tool.pytest.ini_options]` (the former `--cov-fail-under=95` gate is no longer enforced by the build).

## [0.1.1] - 2026-12-15

### Changed
- Added passive 1-pole low-pass noise filtering (`_noise_lp_state`, `_noise_lp_alpha`, `set_noise_cutoff_hz`) inside `StrikeExcitation` (`2200 Hz` default / *Dayan* finger pad, `700 Hz` *Bayan* palm thump) while remaining strictly passive and FTZ-flushed.
- Tuned *Bayan* defaults (`fundamental_hz=82.41`, `cavity_hz=96.0`, `cavity_coupling=0.55`, `heel_pressure=0.25`, `damping=0.18`), `BAYAN_MODE_SPECS`, `Ge`/`Ghe` excitation (`8.0/8.8 ms` pulse, `-110 -> +170` cents over `140 ms`), and `0.92` output scale, removing double-counted `heel_pressure` in `process_sample`.
- Tuned *Dayan* `DAYAN_MODE_SPECS`, `Na`/`Ta`/`Tin`/`Tun` stroke weights and finger-pad excitation, natural membrane-tension pitch-drop (`+35 -> 0` cents over `18 ms` on `Na`/`Ta`/`Tin` preserving `_stroke_decay_scale`), and `0.72` output scale.
- Balanced `TablaConfig` mix (`dayan_level=0.72`, `bayan_level=1.25`).
- Updated `tests/test_hostile_inputs.py` (`peak > 0.002` and `set_noise_cutoff_hz` hostile validation) and added `test_acoustic_spectral_warmth_and_cross_language_parity` in `tests/test_indian_percussion.py` matching Rust reference parity vectors (`< 1e-6`).

## [0.1.0] - 2026-11-29

### Added
- Pure Python parity port of `IND04` (`indian-percussion`).
- `ModalResonator`, `ModalBank`, `HelmholtzCavity`, `StrikeExcitation`, and `SplitMix64` passive 2D state-space physical synthesis primitives.
- Six Indian percussion models: `Tabla` (`Dayan` + `Bayan`), `Mridangam`, `Pakhawaj`, `Ghatam`, `Kanjira`, and `Dholak`.
- Bounded zero-regex iterative *Bol* parser (`parse_bols`, `Bol`, `BolEvent`, `BolSequence`) and tempo-locked `TalaRenderer` (`PercussionInstrument`).
- `indian-percussion.warrant`, `required_capabilities.json` (`[]`), hostile-input tests, and SplitMix64 PBT suite.
