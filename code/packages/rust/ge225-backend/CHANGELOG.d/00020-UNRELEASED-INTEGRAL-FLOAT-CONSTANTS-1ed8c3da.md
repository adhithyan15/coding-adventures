## Unreleased — integral float constants

- `const_*` now accepts `CIROperand::Float` when the value is finite and exactly
  integral (the unified BASIC frontend emits `const_f64 5.0` for `LET A = 5`);
  it lowers to the same `LDA n` as the integer. Fractional/non-finite literals
  fail with `InvalidOperand("... not integral ...")`; they are never truncated,
  since the GE-225 lane is integer-only. Out-of-range values keep
  `ImmediateOutOfRange`.
- f64-typed ops are now allow-listed: only const/mov/ret/add/sub/neg/cmp_* (exact on
  integral values) lower; div, mul, mod, pow, sqrt, conversions, ... fail with
  `InvalidOperand("f64 <op> is not supported on the integer-only GE-225 lane")`, and an
  f64-typed `call_builtin` result (placeholder 0) is refused. Known limit: add/sub/neg
  results have no 20-bit wrap/overflow detection. Tests added.


