## Unreleased — #18486 — `dynamic_arith`: floored modulo lowering

- `dynamic_arith` now maps `modulo` to `i64_mod_floor` rather than truncating `mod`.
  Previously, both `remainder` and `modulo` mapped to truncating `mod`. `remainder`
  truncates (sign follows dividend), but `modulo` must floor (sign follows divisor)
  per Scheme / Twig / VM semantics: `(modulo -7 2) == 1`, `(modulo 7 -2) == -1`.
- Every IIR code-generation backend (`iir-to-wasm`, `iir-to-llvm`, `iir-to-jvm-class-file`,
  `iir-to-cil-bytecode`, `iir-to-beam`, `x86_64-backend`, `aarch64-backend`, `vm-core`,
  `jit-core`) already lowers `i64_mod_floor` per LANG83 PR1b, so routing `modulo` to
  `i64_mod_floor` enables correct floored modulo across all columns.
- Tests: `dynamic_arith::tests::modulo_lowers_to_i64_mod_floor_and_remainder_to_mod`.

