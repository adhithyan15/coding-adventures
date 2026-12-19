## Unreleased — Nib `<<` / `>>` rows on all eight columns (#21477)

- `lang_matrix`: seven Nib rows, each on the eight backend columns and compared at full
  width (`if f(..) == v { return 7; } return 9;`): the issue's reproducer
  (`255u8 << 4 == 240`), u4 masking (`9u4 << 1 == 2`), `>>` on u8 and u4, and the
  NIB00 N4 count rule (count equal to the width gives 0 for `<<` and `>>`, 15 is the
  largest u4 count, 200 on u8).
- nib-conformance: the `#21477` defect rule is removed, the shifts feature is 25/25 on
  the LLVM column, and the ledger and feature table are regenerated (`conversions`,
  `parens-precedence` and `spec-examples` also gain on LLVM now that `hi` and `>>`
  compile).
