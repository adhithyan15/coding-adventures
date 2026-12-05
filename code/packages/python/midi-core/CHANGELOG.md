# Changelog

All notable changes to `coding-adventures-midi-core` will be documented in this file.

## [Unreleased]

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

## [0.1.0] - 2026-11-29

### Added
- Initial pure-Python port of `midi-core` (`DAW03`): `error`, `vlq`, `midi`, `mpe`, `smf`, and `tempo`.
- Strict 4-byte VLQ codec, SMF Type 0/1/2 parser and encoder, MPE zones and *meend* glide helpers, and exact `u64`/`u128` `TempoMap` conversions.
- Warrant specification `midi-core.warrant`, capability manifest (`capabilities: []`), hostile-input tests, and SplitMix64 PBT suite.
