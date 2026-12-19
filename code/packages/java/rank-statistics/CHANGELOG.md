# Changelog

## [Unreleased]

### Changed

- Migrate the test suite off JUnit 5 and Jackson onto `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`, TAP v14) and decode shared JSON fixtures with the in-repo `java/json-value` package through a small test-private `Node` wrapper; every case and assertion is preserved. `jackson-databind` and JUnit are no longer test dependencies; Maven Central is still needed only for JaCoCo. Preserves the 95% JaCoCo instruction-coverage gate (now attached to the `runTests` task).

## 0.1.0

- Add non-mutating sample median and exact order-statistic median interval.
- Pin exact cutoff endpoints for samples up to 10,000 observations.
- Declare the package's explicit pure-computation capability profile.
