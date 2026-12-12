# Changelog

## Unreleased

- `CMP_NE`, `CMP_GT` and `AND_IMM` (any mask) now lower to real instructions instead of comments. Every op without a lowering (`SYSCALL`, ...) and every malformed instruction returns `IrValidationError` (`unsupported_op` / `malformed_instruction`); a table-driven test enforces it.
- Fixed four Nib to 4004 code generation bugs: `ADD`/`ADD_IMM`/`SUB` now emit `CLC` first (stale carry corrupted later arithmetic); `CMP_LT` yields 0/1 via `CMC; TCC` instead of `TCS` (9/10, never 0, so `for` loops never ended); `CMP_EQ` yields 1 when equal (was inverted); `AND` is a branch-free RAL/TCC/ADD sequence because the 4004 has no `AND` instruction.
- Added Go IR-to-Intel-4004 compiler backend.
