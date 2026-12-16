# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Migrated tests from kotlin.test/JUnit 5 to `kotlin/test-bootstrap` (L0 runner via `runTests`); wired `BUILD`/`BUILD_windows`/`settings.gradle.kts`.

## [0.1.0] - 2026-04-16

### Added

- Initial JVM mini-redis core package
- RESP-backed AOF persistence and replay support for durable manager instances
