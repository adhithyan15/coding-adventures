# Changelog

## Unreleased

- Revoke every exact active-stack copy of a handle after its typed HAL close
  succeeds, using reserved generation zero as a tombstone. Failed closes leave
  remaining aliases and slot ownership intact. The eight-bit generation still
  has finite identity outside the active runtime stack.
- Make `reset_vm()` return cleanup failures, retain failed owned GPIO/TCP/UDP
  tokens for retry, and quarantine bytecode until cleanup succeeds. Include the
  transient UDP socket used by DNS exchange in that custody. Bus identifiers
  without a HAL close method remain borrowed and are not reported as released.
- Preflight handle-table capacity before opening GPIO or network resources and
  cap portable handles at 255 entries. Keep cleanup-generation advancement
  stable across failed retries.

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
