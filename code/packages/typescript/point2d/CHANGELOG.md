# Changelog

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, added `BUILD_windows` to build `@coding-adventures/test-bootstrap` and `trig` before running `npm run build` and `npm test`, and added `.gitignore`.

## [0.1.0] - 2026-04-02

### Added
- `Point` class with full 2D vector operations
- `Rect` class with AABB operations (union, intersection, expandBy, containsPoint)
- Comprehensive Vitest test suite
