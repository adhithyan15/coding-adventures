## Unreleased - 2026-12-21 (nib: `true` / `false` literals, #21479)

* `lang_matrix.rs`: nine Nib rows, each on all eight columns and compared at full
  width: `if true`, `let b: bool = false`, a `bool` parameter passed `false`,
  `!!true`, `const T: bool = true`, a `bool` function returning `true`, and
  `let b: bool = x > y` / `x < y` over `u4` and `x >= y` over `u8`. The Nib
  total is now 85 rows / 676 cells; `portable_text_stdout_nib_beam_corpus` and
  `LANG-VM-FEATURE-COVERAGE.md` carry the same numbers.
* `defects.rs`: the `#21479` feature rule is removed.
* The conformance ledger and feature table are regenerated.
