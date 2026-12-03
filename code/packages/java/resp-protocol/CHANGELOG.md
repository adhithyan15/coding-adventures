# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Migrated unit tests off JUnit 5 onto internal `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`, TAP v14 output) with offline Gradle build and shared lock in `BUILD`.

## [0.1.0] - 2026-04-16

### Added

- Initial JVM mini-redis core package
