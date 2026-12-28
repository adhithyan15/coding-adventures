## [Unreleased]

- Canonicalize the test-owned temporary output directory before the WAV sink
  validates it, so platform temporary-directory aliases do not trip the intended
  symlink and junction protections.
- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

