# Changelog

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`); removed
  `vitest.config.ts`. Test count unchanged (67 tests).
- BUILD and BUILD_windows now run `npm run build` (tsc, clean) and `npm test`.
