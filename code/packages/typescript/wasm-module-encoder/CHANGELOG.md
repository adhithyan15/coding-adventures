# Changelog

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, added `BUILD_windows` to build `@coding-adventures/test-bootstrap` and local WASM dependencies before running `npm run build` and `npm test`, removed stale committed build artifacts, and added `.gitignore`.

## 0.1.0

- Initial TypeScript port of the generic WASM module encoder.
