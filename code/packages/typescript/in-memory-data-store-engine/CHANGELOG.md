# Changelog

## Unreleased

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).
- Fixed discriminated-union narrowing on `entry.value.kind` in `src/commands.ts`
  so `tsc` compiles cleanly, and expanded `tests/engine.test.ts` coverage across
  string, hash, list, set, sorted-set, HyperLogLog, expiry, and DB commands.
- Add the TypeScript datastore engine package.
