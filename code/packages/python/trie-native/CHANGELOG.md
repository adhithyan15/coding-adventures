# Changelog

## Unreleased

### Changed — tests on test-bootstrap

- Ported the test suite off pytest/pytest-cov onto `coding_adventures_test_bootstrap` (zero dependencies); 5 tests, run as a standalone script. Removed `pytest`/`pytest-cov` from `pyproject.toml` and the build recipes (`BUILD`, `BUILD_windows`); the Rust extension is still built and staged before the tests run. Native packages test only their public Python interface.

## [0.1.0] - 2026-04-10

### Added

- Initial release of the native trie extension
- `Trie` class wrapping the Rust `trie` crate via `python-bridge`
- Arbitrary Python object values stored in the Rust trie with Python refcount management
- Prefix queries, longest-prefix match, deletion, iteration, and dict-like item access
- `TrieError` and `KeyNotFoundError` exceptions
