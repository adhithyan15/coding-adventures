## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).
- Removed `vitest.config.ts`; added `tests/resolve-ts.mjs` and refreshed
  `package-lock.json`. BUILD/BUILD_windows now run `npm test` (plus building `bytecode-compiler`, whose `exports` point at
  `dist/`). `npm run build` (`tsc`) is deliberately not
  in BUILD: it has pre-existing type errors that Vitest's transpile-only run never
  surfaced; fixing them is out of scope for this mechanical migration.

