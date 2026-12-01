# Changelog

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, added `BUILD_windows`, updated `package-lock.json` to build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

### Added

- Execute all six normative `classical-ciphers-v1` Atbash objects in generated,
  dependency-free native tests pinned to the corpus digest and case roster.

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-03-29

### Added

- Core Atbash cipher implementation with `encrypt()` and `decrypt()` functions
- Full alphabet reversal: A<->Z, B<->Y, C<->X, etc.
- Case preservation: uppercase letters stay uppercase, lowercase stay lowercase
- Non-alphabetic character passthrough: digits, punctuation, whitespace unchanged
- Self-inverse property: encrypt(encrypt(text)) === text
- Comprehensive Vitest test suite with 30+ test cases
- Literate programming style with TSDoc documentation
