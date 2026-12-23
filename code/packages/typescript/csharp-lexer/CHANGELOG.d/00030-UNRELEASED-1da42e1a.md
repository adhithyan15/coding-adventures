## [Unreleased]

### Changed
- Migrated test runner from `vitest` / `@vitest/coverage-v8` to `@coding-adventures/test-bootstrap` and `node --test` with `--experimental-test-coverage`.
- Added conditional `"exports"` (`development`/`module`/`types`/`import`) while preserving `"main": "src/index.ts"`, and added `tests/resolve-ts.mjs` for TypeScript ESM resolution of `forme-cli` closure dependencies.

