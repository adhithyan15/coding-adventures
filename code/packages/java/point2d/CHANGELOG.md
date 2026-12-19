# Changelog

## [Unreleased]

### Changed

- Migrate the test suite off JUnit 5 and Jackson onto `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`, TAP v14) and decode shared JSON fixtures with the in-repo `java/json-value` package through a small test-private `Node` wrapper; every case and assertion is preserved. `jackson-databind` and JUnit are no longer test dependencies; Maven Central is still needed only for JaCoCo. Preserves the 95% JaCoCo line-coverage gate (now attached to the `runTests` task).

### Added

- First Java G2D00 Point/Rect implementation with immutable value records,
  vector arithmetic, normalization at the exact `1e-12` boundary, PHY00
  `Trig.atan2` angle routing, and half-open rectangle operations.
- Native tests (test-bootstrap) for the required G2D00 behaviors and all four checked
  `geometry2d-v1` point-normalization fixtures, including exact origins.
- Local trig composite-build dependency, capability declaration, and a 95%
  line-coverage gate for the package's cross-platform BUILD fronts.
