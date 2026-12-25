# Changelog

All notable changes to `coding-adventures-indian-music-theory` will be documented in this file.

## Unreleased

### Changed
- Ported the test suite off `pytest` / `pytest-cov` onto the zero-dependency `coding_adventures_test_bootstrap` TAP v14 harness: every module under `tests/` now runs standalone and `tests/run_tests.py` registers all of them into one deterministic `Suite`. All 18 tests are preserved with identical assertions.
- `pytest.raises` became the shared `raises(...)` (`match=` text is a substring test; no test relied on regex metacharacters) and test collection became `register_namespace`, both imported from `coding_adventures_test_bootstrap` (no per-package helper copies).
- `BUILD` / `BUILD_windows` now run `tests/run_tests.py` with `PYTHONPATH` pointing at `../test-bootstrap/src`; removed `pytest`, `pytest-cov` and `[tool.pytest.ini_options]` (the former `--cov-fail-under=95` gate is no longer enforced by the build).

## [0.1.0] - 2026-11-29

### Added
- Pure Python parity port of `IND01` (`indian-music-theory`).
- `shruti`: exact-rational 22-Shruti tuning table, iterative Euclidean `gcd_u64`/`gcd_u128`, `RationalRatio` with checked arithmetic and `[1/1, 2/1)` octave folding, and bounded `Sa` frequency transposition.
- `scl`: iterative, regex-free Scala (`.scl`) scale parser (`MAX_SCL_BYTES = 65_536`, `MAX_SCL_DEGREES = 128`) and `export_22_shruti_scl`.
- `raga`: 10 Hindustani *Thaats*, algorithmic 72 Carnatic *Melakartas* across 12 *Chakras*, and 17 canonical Hindustani & Carnatic *Ragas*.
- `tala`: 12 canonical *Talas*, *Laya*/*Layakari* multipliers, deterministic *Sam*-landing `tihai_solve`, and bounded `find_tihai_candidates`.
- `ornament`: continuous *Meend*, *Gamaka*, *Andolan*, and *Kan-Swar* curve generators with `FTZ` (`1.0e-30`) canonicalization.
- `mpe`: 14-bit MPE pitch-bend scaling (`mpe_pitch_bend_14bit`, `mpe_pitch_bend_14bit_f64`), `configure_lower_zone`, `export_ornament_note`, and bounded `encode_midi_messages`.
- `indian-music-theory.warrant`, `required_capabilities.json` (`[]`), unit tests, hostile-input tests, and SplitMix64 PBT suite.
