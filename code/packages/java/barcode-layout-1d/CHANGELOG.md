# Changelog

## [Unreleased]

### Changed

- Migrate the test suite off JUnit 5 and Jackson onto `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`, TAP v14) and decode shared JSON fixtures with the in-repo `java/json-value` package through a small test-private `Node` wrapper; every case and assertion is preserved. `jackson-databind` and JUnit are no longer test dependencies; Maven Central is still needed only for JaCoCo. Preserves the 80% JaCoCo line-coverage gate (now attached to the `runTests` task).

## [0.1.0] — 2026-10-05

### Added

- Pure barcode-layout-1d v1 binary and width expansion, bounded layout, and
  paint-rectangle scene projection.
- Complete 56-case language-neutral corpus runner and native ownership,
  overflow, and text-rejection tests.
