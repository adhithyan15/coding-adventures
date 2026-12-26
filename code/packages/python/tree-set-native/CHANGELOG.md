# Changelog

## Unreleased

### Changed — tests on test-bootstrap

- Ported the test suite off pytest/pytest-cov onto `coding_adventures_test_bootstrap` (zero dependencies); 3 tests, run as a standalone script. Removed `pytest`/`pytest-cov` from `pyproject.toml` and the build recipes (`BUILD`, `BUILD_windows`); the Rust extension is still built and staged before the tests run. Native packages test only their public Python interface.

## [0.1.0] - 2026-04-11

### Added

- Initial release of the native tree set extension
- `TreeSet` class wrapping the Rust `tree-set` crate via `python-bridge`
