# Changelog

## Unreleased

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).
- Fix scratch-register reuse: a left operand sitting in v1 is copied to a distinct temporary before the right operand is compiled (`2 +% 3` was `3 + 3`; also `(a +% 1) +% 2`, `~(a +% 1)`); the live temporaries are preserved across calls.
- Fix parenthesised expressions being dropped (the `(` token was compiled as a leaf).
- Fix `<=` / `>=`, which lowered to strict `>` / `<` with swapped operands; now `NOT GT` / `NOT LT`.
- Fail closed: unknown operators, saturating `+?` and unresolvable names throw instead of returning a default.

## 0.1.0

- Add Nib typed AST to generic IR compilation in TypeScript.
