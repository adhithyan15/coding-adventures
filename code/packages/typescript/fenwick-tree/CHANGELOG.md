# Changelog

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, `BUILD_windows`, updated `package-lock.json` to build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

## 0.1.0

- Initial TypeScript port of the DT06 fenwick-tree package
- Added `FenwickTree`, error types, and O(log n) query/update operations
