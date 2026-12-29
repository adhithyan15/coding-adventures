# Changelog

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, `BUILD_windows`, `package.json`, and `package-lock.json` to build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

## 0.1.0
- Initial TypeScript port of the hash map package.

## 0.2.0

- Add mutable `SeparateChainingHashTable<K, V>` with injected hash/equality,
  separate chaining, bounded uint32 hashes, resizing, and snapshot iteration.
- Preserve immutable `HashMap` behavior and exports.
- Reject reentrant public table calls from hash/equality callbacks before mutation.
- Add model-based replay, coverage, and an opt-in correctness-checked benchmark.
