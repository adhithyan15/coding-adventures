# Changelog

## [Unreleased]

### Changed

- Migrate the test suite off JUnit 5 / `kotlin.test` and Jackson onto `kotlin/test-bootstrap` (`Suite`, `L0Runner`, TAP v14) with a small test-private `Check.kt` (assert* helpers on `expect`) and a test-private `Node.kt` that decodes the shared JSON fixtures with the in-repo `java/json-value` package; every case and assertion is preserved (the test-bootstrap TAP plan has at least as many cases as the JUnit/Jackson run had). `jackson-databind`, JUnit 5 and `kotlin.test` are no longer test dependencies; Maven Central is still needed for the Kotlin plugin/stdlib and JaCoCo. Keeps the 95% JaCoCo line coverage gate, now attached to the `runTests` JavaExec task. `BUILD` and `BUILD_windows` declare `# build-tool: deps=` for `kotlin/test-bootstrap` and the `java/json-value` chain, and `BUILD` takes the shared `jvm-test-bootstrap` lock.

### Added

- First Kotlin G2D00 Point/Rect implementation as immutable data values,
  including vector laws, the strict `<1e-12` normalization guard, local PHY00
  `Trig.atan2`, and half-open rectangle union/intersection.
- Native JUnit tests loading exactly the four checked Point2D cases from the
  mixed `geometry2d-v1` corpus, with exact origin comparisons.
- Composite trig dependency, capability declaration, and 95% JaCoCo line
  verification in both BUILD fronts.
