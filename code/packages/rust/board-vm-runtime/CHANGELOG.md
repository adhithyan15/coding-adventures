# Changelog

## 0.1.0

- Compute signed branch targets with checked index arithmetic and keep runtime
  execution consistent with IR validation for wide backward branches,
  out-of-bounds targets, exact-end branches, and underflow.
- Add deterministic public-API validation for opcode bytes, operand
  truncation, cursor slicing, stack values, buffer bounds, handles, and HAL
  refusal behavior. Scoped LLVM line coverage is 84.43% (835/989 `src/lib.rs`
  lines); fuzzing remains deferred.
- Bound each run slice with an independent remaining-instruction counter.
- Saturate cumulative cursor and report instruction totals at `u32::MAX` so
  diagnostic accounting cannot panic or wrap into extra execution fuel.
