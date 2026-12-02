# Changelog


## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).
## 0.1.0

- add a shared `TypeChecker` contract for TypeScript compiler toolchains
- add `GenericTypeChecker` with full-node hook dispatch and diagnostic helpers
