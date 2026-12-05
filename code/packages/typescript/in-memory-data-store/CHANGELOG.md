# Changelog

## Unreleased

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).
- Expanded `tests/in-memory-data-store.test.ts` to cover modules, command
  helpers, `reset`, `handle`, and `frameToResponseText`.

## 0.1.0

- Add browser-safe composition layer for the in-memory data store stack.
