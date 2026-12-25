# Changelog

All notable changes to the TypeScript matrix package will be documented here.

## Unreleased

### Changed (test runner)

- Regenerated `package-lock.json` after `matrix-rust-napi` dropped Vitest; no source change.

### Added
- Added a `MatrixBackend` contract plus pure-JS `CpuMatrixBackend` with
  `getMatrixBackend`, `setMatrixBackend`, and `resetMatrixBackend`, giving
  browser and host callers a shared dispatch point for dense numeric matrix
  operations.

### Changed
- Exposed `src/matrix.ts` as the package module entry so Vite/browser builds
  can bundle the Matrix implementation as ESM.
- Migrated test runner from Jest (`jest`, `ts-jest`, `@types/jest`) to
  `@coding-adventures/test-bootstrap` + native Node test runner
  (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via
  `tsconfig.test.json` (`dist-test/`), removing `cross-spawn`
  (`GHSA-ghv9-86vm-4v8m`) from the dependency graph (`npm audit` reports 0
  vulnerabilities).
- Added `.js` suffixes to internal relative imports in `src/*.ts` for Node16
  compatibility alongside CommonJS, added `.gitignore`, and removed
  `jest.config.js`.

## [1.1.0] - 2026-04-04

### Added
- **Element access:** `get(row, col)`, `set(row, col, value)` for reading and immutably updating individual elements
- **Reductions:** `sum()`, `sumRows()`, `sumCols()`, `mean()`, `min()`, `max()`, `argmin()`, `argmax()`
- **Element-wise math:** `map(fn)`, `sqrt()`, `abs()`, `pow(exp)` for applying functions to every element
- **Shape operations:** `flatten()`, `reshape(rows, cols)`, `row(i)`, `col(j)`, `slice(r0, r1, c0, c1)`
- **Equality:** `equals(other)` for exact comparison, `close(other, tolerance)` for approximate comparison
- **Factory methods:** `Matrix.identity(n)`, `Matrix.fromDiagonal(values)`
- Comprehensive test suite with 47 tests covering all new and existing operations

## [1.0.0] - 2026-04-03

### Added
- Initial implementation with `zeros`, `add`, `subtract`, `scale`, `transpose`, `dot`
- Support for scalar, 1D array, and 2D array construction
