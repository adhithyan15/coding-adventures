### Fixed

- `nib-ir-compiler` (Rust): `+%` masked every type with 15; it now wraps at the
  operand type's width (`u4` 16, `u8`/`bcd` 256). `ir-to-intel-4004-compiler`
  (Rust) lowers `AND_IMM` for full-nibble masks, so `+%` compiles to 4004 code
  at all, and an op with no lowering is an error instead of an assembly comment.
