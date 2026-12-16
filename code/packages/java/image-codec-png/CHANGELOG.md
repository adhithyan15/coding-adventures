# Changelog

## [Unreleased]

### Changed

- Migrate the test suite off JUnit 5 and Jackson onto `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`, TAP v14) and decode shared JSON fixtures with the in-repo `java/json-value` package through a small test-private `Node` wrapper; every case and assertion is preserved. `jackson-databind` and JUnit are no longer test dependencies; Maven Central is still needed only for JaCoCo. Preserves the 90% JaCoCo line-coverage gate (now attached to the `runTests` task).

## 0.1.0 - 2026-08-20

- Added a pure in-memory Java IC18 PNG encoder and decoder over the repository
  PixelContainer and ZIP-owned raw RFC 1951/CRC-32 surfaces.
- Added exact 85-case portable fixture consumption, foreign ImageIO/JDK-zlib
  encoder evidence, the ordered 29-error taxonomy, all five row filters,
  PLTE/tRNS handling, APNG refusal, exact inflate-consumption checks, and
  caller-lowerable allocation limits.
- Added Gradle, BUILD/BUILD_windows, JaCoCo, documentation, and an empty
  production capability profile.
