# Changelog

## [Unreleased]

### Changed

- Migrate the test suite off JUnit 5 and Jackson onto `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`, TAP v14) and decode shared JSON fixtures with the in-repo `java/json-value` package through a small test-private `Node` wrapper; every case and assertion is preserved. `jackson-databind` and JUnit are no longer test dependencies; Maven Central is still needed only for JaCoCo. The `>= 10 ITF cases` guard that used to run inside the dynamic-test factory is now its own `testCanonicalItfCaseCount` case. Preserves the 95% JaCoCo line-coverage gate (now attached to the `runTests` task).

## 0.1.0

- Initial implementation of pure Java Interleaved 2 of 5 (ITF) barcode encoder.
