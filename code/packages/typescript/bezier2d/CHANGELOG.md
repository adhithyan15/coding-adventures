# Changelog

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`); removed
  `vitest.config.ts`. Test count unchanged (36 tests).
- BUILD and BUILD_windows now run `npm run build` (tsc, clean) and `npm test`.
- `it.each` (unsupported by test-bootstrap) expanded into per-case `it()` loops with identical assertions.
- BUILD builds the `trig` and `point2d` dependencies (they export from `dist/`) before testing; added the missing BUILD_windows.
- Adopt the nine-case G2D02 safe-flattening corpus with finite-segment bounds,
  iterative depth/work budgets, and fail-closed numeric validation.
- Correct the Unix build front so dependency setup cannot change the package
  under test, and raise the production line-coverage floor to 95%.

## [0.1.0] - 2026-04-02

### Added
- `QuadraticBezier` and `CubicBezier` classes with full evaluate/split/toPolyline/boundingBox
