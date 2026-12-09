# Changelog — intel8080-simulator

## [Unreleased]

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

## [0.1.0] - 2026-04-12

### Added

- Initial implementation of the Intel 8080 behavioral simulator (`Intel8080Simulator`, `Intel8080State`, `Intel8080Flags`, `Intel8080Trace`) implementing the SIM00 `Simulator` protocol.
