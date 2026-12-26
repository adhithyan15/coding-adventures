- Migrated tests from Vitest (`vitest`, `@vitest/coverage-v8`, jsdom, Testing Library, `vitest.config.ts`)
  to `@coding-adventures/test-bootstrap` and Node's native test runner
  (`--experimental-transform-types`, `--test-coverage-lines=80`, coverage scoped to `src/lib/**`). The two
  pure-logic test files moved to `tests/` so `tsc -b` and the Pages deploy build never type-check them.
  Tests 20 -> 23; `src/lib` 99.5% lines.
