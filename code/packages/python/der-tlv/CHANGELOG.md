# Changelog

## Unreleased

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_der_tlv.py`).

## 0.1.0 - 2026-09-20

- Added bounded, canonical DER identifier and definite-length framing.
- Added zero-copy element views, exact and remainder decoding, iterative
  sibling cursors, stable payload-blind errors, and explicit resource limits.
- Added all 54 shared DER TLV v1 cases plus 95% branch-aware coverage, Ruff,
  formatting, MyPy, Unix BUILD, and Windows BUILD validation.
