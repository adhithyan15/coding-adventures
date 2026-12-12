## [Unreleased]

### Changed

- Migrated unit and corpus conformance tests off JUnit 5 / `kotlin.test` onto internal `kotlin/test-bootstrap` (`Suite`, `L0Runner`, `Expect`, TAP v14 output) with shared `.build-locks/jvm-test-bootstrap.lock` in `BUILD` and `BUILD_windows`.
