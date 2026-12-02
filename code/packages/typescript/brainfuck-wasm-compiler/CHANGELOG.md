# Changelog

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Added conditional `exports` in `package.json`, `BUILD_windows`, and `.gitignore`, updated `BUILD` to build local prerequisites before running tests, and removed stale committed build outputs under `src/`, `tests/`, and `vitest.config.*`.

## 0.1.1

### Changed

- Added tests for `PackageError` constructor, `optimize: false` constructor option, and
  `writeWasmFile` error wrapping (covers the `tryStage` catch block). These tests bring
  line coverage above the 80% threshold after the vitest 3→4 upgrade exposed gaps.

## 0.1.0

- Initial TypeScript Brainfuck-to-WASM pipeline.
