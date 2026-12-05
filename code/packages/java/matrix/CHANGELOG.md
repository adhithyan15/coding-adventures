# Changelog — matrix (Java)

All notable changes to this package are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/).

## [Unreleased]

### Changed
- Migrated unit tests from JUnit 5 to `java/test-bootstrap` (`com.codingadventures:test-bootstrap:0.5.0`) emitting TAP v14 via `L0Runner`, removing external test dependencies for offline builds.
- Added `BUILD_windows` for Windows parity.

## [0.1.0] — 2026-04-04

### Added
- Initial implementation of Java matrix package.
- Immutable `Matrix` class with 2D array constructor.
- Factory methods: `fromScalar`, `fromArray`, `zeros`.
- Element-wise `add`, `subtract`, `addScalar`, `subtractScalar`.
- `scale` for scalar multiplication.
- `transpose` and `dot` (matrix multiplication).
- Value-based `equals` and `hashCode`.
