### Fixed

- `nib-ir-compiler` / `ir-to-intel-4004-compiler` (Python): Nib to 4004
  fail-closed codegen. Expression temporaries now get distinct registers
  (`2 +% 3` was `3 + 3`; also `(a +% 1) +% 2`, `~(a +% 1)`); parenthesised
  sub-expressions are no longer dropped; `<=` / `>=` now mean `!(a > b)` /
  `!(a < b)` (they were the strict comparisons); `!=` and `>` are lowered
  (`CMP_NE` = `CMP_EQ` with negated carry, `CMP_GT` = swapped `CMP_LT`);
  `AND_IMM` with any mask lowers via the bit-serial AND. Unsupported IR ops,
  `SYSCALL`, saturating `+?`, unknown operators and unresolved names are now
  compile-time errors instead of comments or silent defaults. A table-driven
  test asserts every IR op either lowers to instructions or raises.
