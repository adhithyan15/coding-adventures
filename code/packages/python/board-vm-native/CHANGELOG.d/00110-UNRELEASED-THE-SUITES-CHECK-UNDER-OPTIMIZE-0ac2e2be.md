## Unreleased: the suites check under optimize

### Fixed

- The test suites use `check()` instead of `assert`, which `PYTHONOPTIMIZE`
  strips, so they passed while checking nothing (#24273). The BUILD breaks
  each suite with assertions off and requires it to fail.
