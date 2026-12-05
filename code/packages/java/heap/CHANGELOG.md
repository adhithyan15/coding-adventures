# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Migrated test suite from JUnit 5 to zero-dependency `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`) emitting TAP v14 output and wired `java/test-bootstrap` in `BUILD`, `BUILD_windows`, and `settings.gradle.kts`

## [0.1.0] - 2026-04-16

### Added

- Initial JVM mini-redis core package
