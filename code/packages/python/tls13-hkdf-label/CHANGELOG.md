# Changelog

All notable changes to this package are documented here.

## [Unreleased]

### Changed

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

## [0.1.0] - 2026-11-28

### Added

- Validated immutable HkdfLabel framing API for RFC 9846 §7.1.
- Typed errors and atomic encode-into-buffer behavior.
- Public API replay and separate independent-oracle replay over the canonical corpus.
