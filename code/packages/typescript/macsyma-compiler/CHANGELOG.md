# Changelog

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).
- Added `BUILD` and `BUILD_windows` (the package had none and was invisible to
  CI); they install the transitive `file:` closure leaf-to-root (building
  `symbolic-ir`, whose package `exports` point at `dist/`), then run
  `npm run build` and `npm test`. Added `tests/resolve-ts.mjs`; refreshed
  `package-lock.json`.

## [0.1.0] - 2026-05-08

### Added

- Initial TypeScript MACSYMA AST-to-symbolic-IR compiler.
- Arithmetic, calls, lists, assignment/definition, comparison, logic, and core control-flow IR emission.
