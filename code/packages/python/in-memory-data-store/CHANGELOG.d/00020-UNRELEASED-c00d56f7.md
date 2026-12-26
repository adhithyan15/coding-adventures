## Unreleased

- Port test suite from `pytest` / `pytest-cov` to zero-dependency
  `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_data_store.py`).
- Recreate the BUILD environment with Python 3.13 and run Ruff, formatting,
  strict MyPy with followed local imports, and pytest through the named
  interpreter on both canonical and Windows fronts.
- Replace the broad missing-import suppression with sound response-value and
  decoded-AOF narrowing while preserving runtime behavior.

