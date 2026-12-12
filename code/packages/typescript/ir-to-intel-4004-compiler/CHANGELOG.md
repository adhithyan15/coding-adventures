# Changelog

## Unreleased

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).
- Fix four Nib to 4004 code generation bugs: `ADD`/`ADD_IMM`/`SUB` now emit `CLC` first (stale carry corrupted later arithmetic); `CMP_LT` yields 0/1 via `CMC; TCC` instead of `TCS` (9/10, never 0, so `for` loops never ended); `CMP_EQ` yields 1 when equal (was inverted); `AND` is a branch-free RAL/TCC/ADD sequence because the 4004 has no `AND` instruction.
- `CMP_NE`, `CMP_GT` and `AND_IMM` (any mask) now lower to real instructions instead of comments. Every op without a lowering (`SYSCALL`, `MUL`, `OR`, ...) and every malformed instruction throws `IrValidationError` (`unsupported_op` / `malformed_instruction`); a table-driven test enforces it.

## 0.1.0

- Add Intel 4004 assembly emission from generic IR.
