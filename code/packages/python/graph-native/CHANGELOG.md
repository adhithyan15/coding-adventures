# Changelog

## Unreleased

### Changed — tests on test-bootstrap

- Ported the test suite off pytest/pytest-cov onto `coding_adventures_test_bootstrap` (zero dependencies); 13 tests, run as a standalone script. Removed `pytest`/`pytest-cov` from `pyproject.toml` and the build recipes (`BUILD`, `BUILD_windows`); the Rust extension is still built and staged before the tests run. Native packages test only their public Python interface.
- Dropped the pytest-cov `--cov-fail-under=90` gate along with pytest.

## 0.1.0

- Add the initial Rust-backed DT00 graph package for Python.
- Expose adjacency-list and adjacency-matrix graph representations.
- Expose BFS, DFS, connectivity, cycle detection, shortest path, and minimum spanning tree.
