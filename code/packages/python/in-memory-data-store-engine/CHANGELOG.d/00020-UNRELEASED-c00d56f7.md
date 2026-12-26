## Unreleased

- Port test suite from `pytest` / `pytest-cov` to zero-dependency
  `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_engine.py`).
- Recreate the BUILD environment with Python 3.13 and run Ruff, formatting,
  strict MyPy with followed local imports, and pytest through the named
  interpreter on both canonical and Windows fronts.

