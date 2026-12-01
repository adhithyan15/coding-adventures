### Fixed

- `ir-to-intel-4004-compiler` (TypeScript, the lane behind the nib-web playground): same four Nib to 4004 code generation fixes as the Python lane (`CLC` before `ADD`/`SUB`, `CMP_LT` via `CMC; TCC`, `CMP_EQ` polarity, branch-free `AND` lowering), with end-to-end regression programs in `nib-compiler`.
