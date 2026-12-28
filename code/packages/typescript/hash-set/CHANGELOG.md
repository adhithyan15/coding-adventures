# Changelog

## Unreleased

- Migrated test suite from `vitest` / `@vitest/coverage-v8` to `@coding-adventures/test-bootstrap` and native `node --test --experimental-transform-types` with `--experimental-test-coverage`.

- Add the TypeScript hash-set package.

- Add mutable `OpenAddressingHashSet` and `SeparateChainingHashSet` adapters while preserving the immutable `HashSet` API.
- Require both mutable adapters to reject callback reentrancy without changing set contents.
