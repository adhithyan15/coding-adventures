## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, `BUILD_windows`, `README.md`, `tsconfig.json`, and `package-lock.json` to install and build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

### Added

- Added graph, node, and directed edge property bags using JSON-like scalar values.
- Added weighted directed edge storage with `edgeWeight`, `edgesWeighted`, and `successorsWeighted`.
- Synchronized the canonical `weight` edge property with directed edge weights.

### Changed

- Re-adding an existing directed edge now updates its weight and merges edge metadata.
- TypeScript build now limits compilation to `src/**/*.ts` and emits to `dist`.
