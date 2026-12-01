# Changelog

## Unreleased

- Changed: migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`)
  to `@coding-adventures/test-bootstrap` + native Node test runner
  (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via
  `tsconfig.test.json` (`dist-test/`).
- Changed: updated `BUILD`, `BUILD_windows`, and `package-lock.json` to build
  `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

## 0.1.0

- add a shared `TypeChecker` contract for TypeScript compiler toolchains
- add `GenericTypeChecker` with full-node hook dispatch and diagnostic helpers
