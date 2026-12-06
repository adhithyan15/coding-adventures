# Changelog

## Unreleased

### Changed
- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

### Added
- Standalone paired driver for repeated checked insertion versus Floyd
  construction, reusing the Python heap and shared microbenchmark packages.
- Fake-clock checks and a real default 40-pair CLI smoke with no timing gate.
- Report OS and architecture metadata from interpreter compile/runtime constants,
  without calling host-probing platform helpers.
