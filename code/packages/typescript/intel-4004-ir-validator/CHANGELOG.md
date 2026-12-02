# Changelog

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD` and `BUILD_windows`, updated `package-lock.json` to build `@coding-adventures/test-bootstrap` and `@coding-adventures/compiler-ir` first, and added `.gitignore`.

## 0.1.0

- Add Intel 4004 feasibility validation for generic IR programs.
