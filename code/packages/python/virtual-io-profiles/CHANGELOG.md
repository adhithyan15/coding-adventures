# Changelog

All notable changes to this package are documented here.

## [Unreleased]

### Changed

- Migrated test runner from `pytest` / `pytest-cov` to `coding_adventures_test_bootstrap` TAP v14 runner.

## [0.1.0] - 2026-11-29

### Added

- Pure immutable-state reducers for the HOS03 virtual readiness and completion
  profiles.
- Bounded canonical state validation and stable semantic rejection effects.
- Exact empty HOS03 `clock.tick` handling as a profile no-op, with Machine
  tick/history coverage.
