# Changelog — activation-functions (Kotlin)

All notable changes to this package are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/).

## [Unreleased]

### Changed
- Migrated test suite from JUnit 5 / `kotlin.test` to `kotlin/test-bootstrap` (`L0Runner` TAP v14 runner via `runTests` `JavaExec` task).
- Added `BUILD_windows` and `.build-locks` coordination in `BUILD` for composite `kotlin/test-bootstrap` builds.

## [0.1.0] — 2026-04-04

### Added
- Initial implementation of Kotlin activation-functions package.
- Sigmoid, ReLU, Tanh with derivatives.
- JUnit 5 test suite with parity vectors from ML04 spec.
