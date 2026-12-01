# Changelog

All notable changes to `@coding-adventures/tree-set` will be documented in this file.

## Unreleased

- Changed: migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`)
  to `@coding-adventures/test-bootstrap` + native Node test runner
  (`node --experimental-test-coverage --test-coverage-lines=90 --test`) via
  `tsconfig.test.json` (`dist-test/`), and added unit tests covering deletion,
  extrema, iteration, and edge cases.
- Changed: updated `BUILD`, `BUILD_windows`, and `package-lock.json` to build
  `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

## 0.1.0

- Added a browser-safe ordered set with sorted operations and set algebra.

