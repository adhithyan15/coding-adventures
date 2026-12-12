# Changelog — matrix (Kotlin)

All notable changes to this package are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/).

## [Unreleased]

### Changed

- Migrated the test suite off JUnit 5 and `kotlin.test` onto `kotlin/test-bootstrap` (TF01g Level 0 runner + TAP v14 output).
- Added `BUILD_windows` for Windows CI build-front parity.

## [0.1.0] — 2026-04-04

### Added
- Initial implementation of Kotlin matrix package.
- Immutable `Matrix` class with operator overloading (+, -, *).
- Factory methods: `fromScalar`, `fromArray`, `zeros`, `of`.
- `transpose` and `dot` (matrix multiplication).
- Value-based `equals` and `hashCode`.
