# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Migrated unit tests off JUnit 5 / `kotlin.test` onto internal `kotlin/test-bootstrap` (`Suite`, `L0Runner`, `Expect`, TAP v14 output) with shared `.build-locks/jvm-test-bootstrap.lock` in `BUILD` and `BUILD_windows`.

## [0.1.0] - 2026-04-16

### Added

- Initial JVM mini-redis core package
