# Changelog

All notable changes to this package will be documented here.

## [Unreleased]

### Changed

- Migrated test suites (`tests/test_hamurabi.lua`, `tests/test_conformance.lua`, `BUILD`, `BUILD_windows`) off `busted` onto `coding_adventures.test_bootstrap` (`Harness.Suite`, `Expect.expect`, `Harness.run_main` with TAP v14 output).

## [0.1.0] - 2026-11-15

### Added

- Initial pure deterministic simulation core for Hamurabi (GAME01).
- 64-bit PCG32 pseudorandomness with stream ID 54 (inc = 109).
- Immutable value transitions (VER04m).
- 26-CWE weakness closure and adversarial tests (VER15).
- Shared corpus conformance test suite against cases.json.
