# Changelog

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).
- Added `BUILD` and `BUILD_windows` (the package had none and was invisible to
  CI); they install the transitive `file:` closure leaf-to-root, then run
  `npm run build` and `npm test`. Added `tests/resolve-ts.mjs`; refreshed
  `package-lock.json`.

## [0.1.0] - 2026-05-08

### Added

- Initial grammar-driven TypeScript MACSYMA parser.
- Statically linked compiled parser grammar.
