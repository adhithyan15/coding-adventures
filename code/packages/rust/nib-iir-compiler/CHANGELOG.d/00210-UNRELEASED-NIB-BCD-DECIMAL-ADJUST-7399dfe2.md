## Unreleased - 2026-12-26 (nib: `bcd` arithmetic is decimal, #21473)

- `bcd +` is now `(a + b) mod 10` (NIB00 N3): `add`, `cmp_ge 10`, a branch and
  `sub 10` in ordinary core IIR, so every engine gets it. `mod` was not used
  because the compiled JIT tier refuses it.
- `bcd +?` clamps at 9 (it clamped at 255).
- `bcd` `const`/`static` initialisers fold mod 10 (`9 + 1` folded to 10).
- Two scratch slots, `bcd.ten` and `bcd.over`, are shared by every adjust in a
  function to spare BEAM registers. One boundary bundle (`edge-bcd-add-var`)
  now exceeds the 255-register limit on BEAM (#21505).

