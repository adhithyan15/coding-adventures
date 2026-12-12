## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).
- Updated `BUILD` and `BUILD_windows` to build `typescript/test-bootstrap`, run
  `npm run build` (`tsc`), and run `npm test`.
