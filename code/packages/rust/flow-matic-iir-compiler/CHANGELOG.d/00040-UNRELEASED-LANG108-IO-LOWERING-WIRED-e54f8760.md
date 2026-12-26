## Unreleased — 2026-12-26 — LANG108: each READ-ITEM field is guarded by `input_more`

`input_i64` now traps at end of input, so a record that ends early is filled
with 0 by the compiled program itself.

