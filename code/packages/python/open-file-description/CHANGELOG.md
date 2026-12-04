# Changelog

## [Unreleased]

### Changed

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_table.py`).

## 0.1.0

- Add a pure, bounded descriptor-table and shared open-file-description model.
- Add canonical detached snapshots, validated replay restore, and atomic
  operation rejection.
- Count UTF-16 string units without allocating an encoded copy.
