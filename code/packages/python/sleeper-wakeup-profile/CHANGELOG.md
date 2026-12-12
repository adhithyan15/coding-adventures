# Changelog

## Unreleased

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_profile.py`).

## 0.1.0

- Add the pure detached HOS04e sleeper/wakeup reducer over HOS04a and HOS04d.
- Keep explicit virtual time, stable deadline/timer-ID wake ordering, and
  transactional failure behavior.
- Add build-only HOS03 Machine composition verification using the same sleeper
  fixture, without an HOS03 runtime dependency.
