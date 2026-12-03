### Fixed

- `ir-to-intel-4004-compiler` (Python): four Nib to Intel 4004 code generation
  bugs (backlog PF-046i/j). `ADD`/`ADD_IMM`/`SUB` now emit `CLC` first so a stale
  carry no longer corrupts later arithmetic; `CMP_LT` yields 0/1 via `CMC; TCC`
  instead of `TCS` (which never produced 0, so `for` loops never ended);
  `CMP_EQ` now yields 1 when equal; `AND` (`&`, `&&`) is lowered to a
  branch-free RAL/TCC/ADD sequence because the 4004 has no `AND` instruction.
  End-to-end regression tests in `nib-compiler` run each program on both the
  behavioural and gate-level simulators.
