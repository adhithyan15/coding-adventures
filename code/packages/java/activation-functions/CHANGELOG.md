# Changelog — activation-functions (Java)

All notable changes to this package are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/).

## [0.2.0] — 2026-12-01

### Changed
- Migrated test suite from JUnit 5 to zero-dependency `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`) emitting TAP v14 output.
- Added `BUILD_windows` and wired `java/test-bootstrap` in `BUILD`, `BUILD_windows`, and `settings.gradle.kts`.

## [0.1.0] — 2026-04-04

### Added
- Initial implementation of Java activation-functions package.
- Sigmoid, ReLU, Tanh with derivatives.
- JUnit 5 test suite with parity vectors from ML04 spec.
