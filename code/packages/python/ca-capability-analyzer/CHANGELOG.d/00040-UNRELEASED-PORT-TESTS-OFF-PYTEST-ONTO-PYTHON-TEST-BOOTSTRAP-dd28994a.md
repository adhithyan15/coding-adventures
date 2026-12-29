## Unreleased - Port tests off pytest onto python/test-bootstrap

- Ported the test suite off `pytest` / `pytest-cov` onto the zero-dependency `coding_adventures_test_bootstrap` TAP v14 harness: every module under `tests/` runs standalone and `tests/run_tests.py` registers all of them into one deterministic `Suite`. All 51 tests are preserved with identical assertions.
- `pytest.raises` / `pytest.MonkeyPatch` became the shared `raises(...)` / `MonkeyPatch` and test collection became `register_namespace`, all imported from `coding_adventures_test_bootstrap`. The small `tests/_scratch.py` (`@scratch`) supplies each test its `tmp_path` via `tempfile.TemporaryDirectory` (patches are undone before the directory is removed) and captures stdout/stderr per test. Tests still write only inside temp directories and read only the repo packages they already scanned.
- `BUILD` / `BUILD_windows` run `tests/run_tests.py` with `PYTHONPATH` including `../test-bootstrap/src`; removed `pytest`, `pytest-cov` and `[tool.pytest.ini_options]` (the former `--cov-fail-under=95` gate is no longer enforced by the build).

