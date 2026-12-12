### Fixed

- `nib-ir-compiler` / `ir-to-intel-4004-compiler` / `nib-compiler` (Go): distinct
  registers for expression temporaries (`2 +% 3` was `3 + 3`), parenthesised
  sub-expressions no longer dropped, `<=` / `>=` now correct, `!=` / `>` /
  any-mask `AND_IMM` lowered, and unsupported IR ops, `SYSCALL`, saturating
  `+?`, unknown operators and unresolved names are compile errors instead of
  comments or silent defaults (`CompileNibChecked`). Table-driven test: every
  IR op lowers to instructions or errors.
