# Changelog

All notable changes to `coding-adventures-indian-plucked-drone` will be documented in this file.

## Unreleased

### Changed
- Ported the test suite off `pytest` / `pytest-cov` onto the zero-dependency `coding_adventures_test_bootstrap` TAP v14 harness: every module under `tests/` now runs standalone and `tests/run_tests.py` registers all of them into one deterministic `Suite`. All 32 tests are preserved with identical assertions.
- `pytest.raises` became the shared `raises(...)` (`match=` text is a substring test; no test relied on regex metacharacters) and test collection became `register_namespace`, both imported from `coding_adventures_test_bootstrap` (no per-package helper copies).
- `BUILD` / `BUILD_windows` now run `tests/run_tests.py` with `PYTHONPATH` pointing at `../test-bootstrap/src`; removed `pytest`, `pytest-cov` and `[tool.pytest.ini_options]` (the former `--cov-fail-under=95` gate is no longer enforced by the build).

## [0.1.0] - 2026-11-29

### Added
- Pure Python parity port of `IND02` (`indian-plucked-drone`).
- `error.py` with `IndianInstrumentError`, deterministic `SplitMix64` PRNG, FTZ (`1.0e-30`) canonicalization, and fail-closed CWE-20/CWE-190/CWE-369/CWE-400 validators.
- `jawari.py` (`JawariBridge`, `JawariConfig`) implementing asymmetric grazing reflection (`|R| <= 1.0`), DC-preserving orthogonal symmetric lattice allpass dispersion, and bounded *jiva* cotton-thread shimmer.
- `waveguide.py` (`PluckedString`, `StringParams`) with continuous fractional-delay interpolation (`MAX_DELAY_SAMPLES = 20_000`) and click-free *meend*/glide smoothers.
- `taraf.py` (`TarafBank`, `TarafConfig`) supporting up to `MAX_TARAF_STRINGS = 16` passively coupled sympathetic strings (`|k| < 1.0`).
- `tanpura.py` (`TanpuraSynth`, `TanpuraConfig`, `TanpuraTuning`) and `sitar.py` (`SitarSynth`, `SitarConfig`) with transactional `render_block` and `render_block_with_meend`.
- `instruments.py` (`ModalBodyResonator`, `ModalSpec`, `SarodSynth`, `VeenaSynth`, `SantoorSynth`) with up to `MAX_MODES = 32` coupled-form modes and `MAX_STRINGS = 32` strings.
- `indian-plucked-drone.warrant`, `required_capabilities.json` (`[]`), unit tests, hostile-input tests, and SplitMix64 PBT suite.
