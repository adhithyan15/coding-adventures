# Changelog

## Unreleased

### Changed — tests on test-bootstrap

- Ported the test suite off pytest/pytest-cov onto `coding_adventures_test_bootstrap` (zero dependencies); 4 tests, run as a standalone script. Removed `pytest`/`pytest-cov` from `pyproject.toml` and the build recipes (`BUILD`, `BUILD_windows`); the Rust extension is still built and staged before the tests run. Native packages test only their public Python interface.

## [0.1.0] - 2026-04-10

### Added

- Initial release of the native heap extension
- `MinHeap` and `MaxHeap` classes wrapping the Rust `heap` crate via `python-bridge`
- Module functions: `heapify`, `heap_sort`, `nlargest`, and `nsmallest`
- Python-object comparison support inside the native heap wrapper
