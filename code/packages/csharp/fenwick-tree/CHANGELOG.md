# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Port test suite off external xUnit / NuGet packages onto the zero-dependency `csharp/test-bootstrap` Level 0 TAP v14 harness (`PORT-CS-03`).

## [0.1.0] - 2026-04-16

### Added

- Literate `FenwickTree` implementation for prefix sums, range sums, and point
  updates
- Error-aware search helpers covering empty trees, invalid indices, and
  out-of-range order statistics
- Deterministic tests covering construction, updates, order statistics, and
  brute-force correctness checks
