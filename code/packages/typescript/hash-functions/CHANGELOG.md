# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`), updated `BUILD`, added `BUILD_windows`, and added `.gitignore`.

## [0.1.0] - 2026-04-25

### Added

- Initial TypeScript hash-functions package.
- FNV-1a 32-bit and 64-bit implementations.
- DJB2, polynomial rolling hash, and MurmurHash3 32-bit implementations.
- Deterministic avalanche and bucket-distribution analysis helpers.
- Unit tests covering source-of-truth vectors and edge cases.
