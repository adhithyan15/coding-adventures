# Changelog

All notable changes to the BLAS library (TypeScript) will be documented here.

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Added conditional `exports` in `package.json`, added `.gitignore`, and updated `BUILD` and `BUILD_windows` to build `@coding-adventures/test-bootstrap` and all local prerequisites before running tests.

## [0.1.0] - 2026-03-20

### Added

- Core types: `Vector`, `Matrix`, `StorageOrder`, `Transpose`, `Side` enums
- Conversion utilities: `fromMatrixPkg()`, `toMatrixPkg()` for bridging to existing matrix package
- `BlasBackend` interface with full BLAS Level 1/2/3 operations
- `MlBlasBackend` interface extending BlasBackend with ML operations
- `BackendRegistry` with auto-detection priority ordering
- `createBlas()` and `useBackend()` convenience API
- **CpuBlas** -- pure TypeScript reference implementation (implements MlBlasBackend)
