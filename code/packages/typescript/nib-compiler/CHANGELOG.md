# Changelog

## Unreleased

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).
- Add end-to-end regression tests (`tests/codegen-regressions.test.ts`) for the four code generation bugs fixed in `ir-to-intel-4004-compiler`.

## 0.1.0

- Add end-to-end Nib source to Intel HEX compilation in TypeScript.
