# Changelog

## Unreleased

### Added

- Adopt the nine-case G2D02 safe-flattening corpus with finite-segment bounds,
  iterative depth/work budgets, and fail-closed numeric validation.
- Raise the package coverage floor to 95%.

### Changed

- Migrate test suite off `pytest` / `pytest-cov` onto zero-dependency
  `coding-adventures-test-bootstrap` (TAP v14 `# tf-lane: python`, `--seed` support).

## [0.1.0] - 2026-04-02

### Added
- `QuadraticBezier` and `CubicBezier` frozen dataclasses
