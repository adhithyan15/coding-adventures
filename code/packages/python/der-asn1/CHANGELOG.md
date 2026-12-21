# Changelog

## Unreleased

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_der_asn1.py`).
- Hardened OBJECT IDENTIFIER values with decoder-only construction and detached
  immutable encodings.

## 0.1.0 - 2026-09-20

- Added bounded typed DER values, implicit and constructed helpers, shared
  depth and total-element accounting, transactional cursors, stable redacted
  errors, and OBJECT IDENTIFIER arc limits.
- Added all 122 language-neutral DER ASN.1 v1 cases with 97% line coverage,
  Ruff, formatting, MyPy, and Unix/Windows BUILD validation.
