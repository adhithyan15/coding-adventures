## Unreleased — Serialize build-tool coverage test files

- Run build-tool test files one at a time during coverage to reduce process
  contention in CI. Keep the same suite, file timeout, and coverage thresholds.
