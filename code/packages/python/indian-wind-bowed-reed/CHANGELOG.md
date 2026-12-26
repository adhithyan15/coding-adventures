# Changelog

All notable changes to `coding-adventures-indian-wind-bowed-reed` will be documented in this file.

## Unreleased

### Changed
- Ported the test suite off `pytest` / `pytest-cov` onto the zero-dependency `coding_adventures_test_bootstrap` TAP v14 harness: every module under `tests/` now runs standalone and `tests/run_tests.py` registers all of them into one deterministic `Suite`. All 26 tests are preserved with identical assertions.
- `pytest.raises` became the shared `raises(...)` (`match=` text is a substring test; no test relied on regex metacharacters) and test collection became `register_namespace`, both imported from `coding_adventures_test_bootstrap` (no per-package helper copies).
- `BUILD` / `BUILD_windows` now run `tests/run_tests.py` with `PYTHONPATH` pointing at `../test-bootstrap/src`; removed `pytest`, `pytest-cov` and `[tool.pytest.ini_options]` (the former `--cov-fail-under=95` gate is no longer enforced by the build).

## [0.1.0] - 2026-11-29

### Added
- Pure Python parity port of `IND03` (`indian-wind-bowed-reed`).
- Shared DSP & expression primitives (`SplitMix64`, `WaveguideDelay`, `OnePoleLoss`, `DcBlocker`, `FormantSpec`, `FormantFilter`, `FormantBank`, `PitchExpression`).
- `Bansuri` bamboo side-blown flute waveguide synthesizer.
- `Shehnai` quadruple-reed conical oboe and nasal formant synthesizer.
- `Harmonium` polyphonic free-reed aerophone with 22-Shruti/12-TET tuning, coupled bellows, reed banks, and 4 drone stops.
- `Sarangi` bowed fretless lute with 3 main gut strings, up to 36 sympathetic *taraf* strings, passive scattering bridge, and body formants.
- `indian-wind-bowed-reed.warrant`, `required_capabilities.json` (`[]`), hostile-input tests, and SplitMix64 PBT suite.
