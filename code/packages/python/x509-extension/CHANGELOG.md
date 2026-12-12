# Changelog

## [Unreleased]

### Changed

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_x509_extension.py`).

## 0.1.0 - 2026-09-26

- Added bounded generic RFC 5280 Extension decoding with omitted-default
  critical handling, shared decoder budgets, stable redacted errors, opaque
  detached extension values, decoder-only value construction, and all 48
  portable conformance cases.
