# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, added `BUILD_windows`, updated `package-lock.json` to build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

## [0.1.0] - 2026-03-29

### Added

- Core Caesar cipher operations: `encrypt`, `decrypt`, `rot13`
- Brute-force attack function returning all 25 possible decryptions
- Frequency analysis using chi-squared statistic against English letter frequencies
- English letter frequency table (`ENGLISH_FREQUENCIES`)
- `BruteForceResult` type for brute-force output
- Comprehensive test suite with 95%+ coverage
- Literate programming style with extensive JSDoc documentation
