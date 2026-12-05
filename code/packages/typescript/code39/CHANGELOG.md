# Changelog

All notable changes to this package will be documented in this file.

## [0.1.1] - 2026-12-01

### Changed

- Migrated test suite from `vitest` / `@vitest/coverage-v8` to `@coding-adventures/test-bootstrap` and native `node --test` with `--experimental-test-coverage`.
- Added conditional package `exports`, `tsconfig.test.json`, and `BUILD_windows`.

## [0.1.0] - 2026-03-25

### Added

- Dependency-free Code 39 encoder
- Explicit normalization, encoded-character, and run-expansion APIs
- Translation from Code 39 runs to backend-neutral draw instructions
- Configurable geometry for quiet zones, widths, and optional text
