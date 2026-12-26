## Unreleased — LANG100 — integer remainder by zero raises `Trap.DivZero`

- Integer `mod` checks both runtime operands, then raises the registered
  `Trap.DivZero` before calling `erlang:rem/2` when the divisor is zero.
- A non-integer operand branches to the existing BIF path, preserving Erlang's
  `badarith` behavior. Signed nonzero truncating remainder is unchanged.
- Direct IIR tests cover guard order, integer zero/nonzero, and both
  non-integer operand positions. The ignored LangAot gate executes canonical
  source IIR and mixed-kind direct IIR under real Erlang for literal/dynamic
  zero, signed controls, and preserved generic `badarith` behavior.

