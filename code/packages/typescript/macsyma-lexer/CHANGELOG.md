# Changelog

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).
- Added `BUILD` and `BUILD_windows` and removed the `PENDING` entry from
  `code/BUILD-EXEMPTIONS`.

## [0.1.0] - 2026-05-08

### Added

- Initial grammar-driven TypeScript MACSYMA tokenizer.
- Statically linked compiled token grammar.
