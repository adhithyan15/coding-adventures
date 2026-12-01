# Changelog

## Unreleased

- Fixed scratch-register reuse: a left operand sitting in v1 is copied to a distinct temporary before the right operand is compiled (`2 +% 3` was `3 + 3`; also `(a +% 1) +% 2`, `~(a +% 1)`); live temporaries are preserved across calls.
- Fixed parenthesised expressions being dropped (the `(` token was compiled as a leaf).
- Fixed `<=` / `>=`, which lowered to strict `>` / `<` with swapped operands; now `NOT GT` / `NOT LT`.
- Fail closed: unknown operators, saturating `+?` and unresolvable names (including static reads) now abort compilation. Added `CompileNibChecked` returning an error; `CompileNib` panics with the same message.
- Added Go port of the Nib IR compiler.
- Add `CallSafeConfig` to reserve argument registers separately from local
  temporaries for RISC-V call-safe IR.
