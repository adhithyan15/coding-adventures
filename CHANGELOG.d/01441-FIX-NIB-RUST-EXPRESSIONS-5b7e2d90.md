### Fixed

- `nib-ir-compiler` / `ir-to-intel-4004-compiler` (Rust): comparisons, `-`,
  chained `+` and parenthesised sub-expressions now compile and run correctly on
  the 4004. Operands get distinct registers (`2 +% 3` was `3 + 3`), `<=` / `>=`
  are negated strict comparisons, and `CMP_LT` / `CMP_EQ` yield a real 0/1 using
  the fixed sequences from the Python lane. `if`, `for` and `&` are still
  rejected (next change).
