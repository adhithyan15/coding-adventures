# Changelog

## [Unreleased]

### Changed

- Migrated unit tests off `kotlin.test` / JUnit 5 onto internal `kotlin/test-bootstrap` (`Suite`, `L0Runner`, `Expect`, TAP v14 output) with shared `.build-locks/jvm-test-bootstrap.lock` in `BUILD` and `BUILD_windows`.

## 0.1.0

- Initial Kotlin port of the mini-sqlite `sql-backend` contract.
