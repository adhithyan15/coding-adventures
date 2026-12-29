## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Added `tests/resolve-ts.mjs`, `BUILD_windows`, and `.gitignore`, updated `BUILD` to build local prerequisites before running tests, and removed stale committed build outputs under `src/`, `tests/`, and `vitest.config.*`.

