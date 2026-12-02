# Changelog

All notable changes to this package will be documented in this file.

## [0.1.1] - 2026-12-01

### Changed

- Migrated test suite from `vitest` / `@vitest/coverage-v8` to `@coding-adventures/test-bootstrap` and native `node --test` with `--experimental-test-coverage`.
- Added conditional package `exports`, `tsconfig.test.json`, `tests/resolve-ts.mjs`, `BUILD_windows`, `README.md`, and `CHANGELOG.md`.

## [0.1.0] - 2026-03-24

### Added

- CommonMark 0.31.2 compliant parser emitting `@coding-adventures/document-ast` `DocumentNode` trees across all 652 spec examples.
