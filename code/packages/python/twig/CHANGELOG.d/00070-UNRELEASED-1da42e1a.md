## [Unreleased]

### Fixed

- Canonicalized the expected source paths in module-resolver tests so they match
  the resolver's resolved-path contract on Windows and POSIX. Added lexical
  `..` search-path fixtures and an export assertion to retain the first-hit
  behavior check.

### Changed

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

