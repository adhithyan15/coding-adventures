# Changelog

## [Unreleased]

### Changed

- Migrate the test suite off JUnit 5 and Jackson onto `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`, TAP v14) and decode shared JSON fixtures with the in-repo `java/json-value` package through a small test-private `Node` wrapper; every case and assertion is preserved. `jackson-databind` and JUnit are no longer test dependencies; Maven Central is still needed only for JaCoCo. Preserves the 95% JaCoCo line-coverage gate (now attached to the `runTests` task).

## 0.1.0 — 2026-10-08

- Add W3C SVG endpoint-to-center conversion with strict degeneracy thresholds and line fallback.
- Add finite, one-turn center evaluation, tangents, analytic bounds, and bounded cubic approximation.
- Consume all 11 neutral Arc2D geometry fixtures and native edge cases.
