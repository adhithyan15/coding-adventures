### Fixed

- `nib-ir-compiler` / `ir-to-intel-4004-compiler` / `intel-4004-assembler`
  (Rust): `if` / `else`, `for`, `&` and `&&` now compile and run correctly on
  the 4004. `AND` and `AND_IMM` are a bit-serial RAL/TCC/ADD sequence (the 4004
  has no AND), `BRANCH_Z` / `BRANCH_NZ` lower to `LD; JCN`, `return` emits
  `RET`, and a `JCN` whose target is on another page is an assembler error. The
  Rust lane now matches the Python, TypeScript and Go lanes; `while`, `|`, `^`,
  `||`, `!`, `~`, `+?`, `*` and shifts are still rejected.
