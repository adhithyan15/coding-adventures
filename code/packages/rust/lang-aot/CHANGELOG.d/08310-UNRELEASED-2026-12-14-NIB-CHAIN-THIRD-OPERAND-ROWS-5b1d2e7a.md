## Unreleased - 2026-12-14 (Nib third-operand chain rows, #21519)

Two Nib rows that FAIL on a checker that types an operator chain from its first
two operands only: `a +? b +? (200 + 100)` at `u8` (44, not a clamped 255) and
`a +? b +? (15 + 1)` at `u4` (2, not 15).  The third operand is a literal-only
subtree that must take its sibling's type and wrap before the saturating add;
`+?` is used because every backend lowers it, unlike `>>`.  Verified against
the previous checker at the `nib-iir-compiler` level (`tests/chain_typing.rs`).

Nib count pin 61 / 484 -> 63 / 500, in the `(Language::Nib, rows, cells)` tuple,
`portable_text_stdout_nib_beam_corpus` and the Nib row of
LANG-VM-FEATURE-COVERAGE.md.
