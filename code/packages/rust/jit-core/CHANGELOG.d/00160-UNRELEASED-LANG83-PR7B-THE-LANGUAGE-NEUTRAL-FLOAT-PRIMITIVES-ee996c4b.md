## Unreleased — LANG83 PR7b — the language-neutral float primitives

- **New bytecodes `CLASS_F64` (0x5D), `DIGITS_F64` (0x5E), `EXP10_F64`
  (0x5F)**, shaped like `SIGNBIT_F64`: a float register in, an ordinary
  integer register out, computed by `vm_core::float_format` (the VM's own
  core, so the tiers agree). 0x59–0x5C are the int⇄float conversion
  bytecodes (below). The one-operand float ops now share an `f64_unary`
  table; a dest that is also a float register is refused, as for
  `f64_signbit`. A propagated float literal operand is accepted.
- `OP_SUPPORT`: `f64_class`, `f64_digits`, `f64_exp10` are `Lowered`; the
  declaration test types their result `i64`.
- Tests: `f64_digit_queries_read_a_float_register`, refusal cases, and the
  truncated-bytecode check for the three tags.

