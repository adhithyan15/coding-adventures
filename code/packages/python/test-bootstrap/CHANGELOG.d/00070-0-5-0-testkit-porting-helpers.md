## 0.5.0 - Porting helpers (`testkit.py`)

### Added
- `testkit.py`: `raises(exc, match=None)` (+ `ExceptionInfo`), `approx(...)`,
  `parametrize(...)`, `register_namespace(...)` (functions and `Test*` classes
  with `setup_method` / `teardown_method`), `MonkeyPatch`, `sanitize_test_id`.
  Pure in-memory code; `required_capabilities.json` stays empty. Temporary
  directories, `chdir`, environment patching and skip/xfail outcomes are
  deliberately not provided (see `code/specs/TF01c-python-test-bootstrap.md` §8).
- `tests/test_testkit.py`: 28 tests, 100% coverage of the new module.
- All helpers are exported from `coding_adventures_test_bootstrap`.

### Why
Ported suites (the remaining pytest-based Python packages) use `pytest.raises`
(~850 call sites), `approx`, `parametrize`, test classes and `monkeypatch`.
One audited implementation here replaces dozens of per-package copies.
