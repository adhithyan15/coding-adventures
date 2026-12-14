## Unreleased - 2026-12-14 (Nib narrow-width wrap rows, #21502 / #21512)

Eight Nib rows on all eight columns pin that plain `+ - *` and shifts wrap
modulo 2^width of the Nib type: u8 subtraction of two call results going below
zero (the #21502 repro, plus a halved variant the 8-bit exit status cannot
collapse), constant-folded `+%` / `+` / `0 - 1` / `3 - 5` / `1 << 8` on u8, and
u4 `3 - 5` / `15 + 3`. Nib count pin 37 / 296 -> 45 / 358 (the `1 << 8` row runs on six columns: LLVM and native AOT do not lower `shl`), the BEAM corpus
count and the LANG-VM-FEATURE-COVERAGE.md Nib row move with it.
