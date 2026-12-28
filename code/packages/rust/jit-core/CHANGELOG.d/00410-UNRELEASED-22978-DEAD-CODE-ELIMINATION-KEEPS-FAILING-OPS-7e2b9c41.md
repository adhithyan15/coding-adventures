## Unreleased — dead-code elimination keeps every op that can fail (#22978)

### Fixed

- `JITCore` optimises before the backend compiles, so an unread `load_mem`,
  `load_reg`, `div`, `real_to_int_trunc` and the like was deleted and the
  compiled function returned normally where the interpreter traps or raises.
- `CIRInstr::is_pure` is now an allow-list (`const`, `mov`, `cast`, `cmp_eq`,
  `cmp_ne`, and integer arithmetic on literals that provably fits). Every other
  op is kept, including ops added later. This also means unread arithmetic on
  registers, the wrapping forms included, and unread `str_len` are no longer
  removed. Shifts are not pure: a non-integer operand is a `TypeError`.
