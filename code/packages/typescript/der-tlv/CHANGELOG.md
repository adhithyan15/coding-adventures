# Changelog

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=95 --test-coverage-branches=90 --test-coverage-functions=95 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, `BUILD_windows`, and `package-lock.json` to install and build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

## 0.1.0 - 2026-09-20

- Added bounded canonical DER TLV framing and all 54 portable fixtures.
- Validated and snapshotted runtime limit objects so non-finite values and
  caller mutation cannot bypass resource bounds, including accessor-backed
  limits, resizable input buffers, and shadowed typed-array properties.
