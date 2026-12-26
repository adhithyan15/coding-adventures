## [0.51.0] — 2026-10-20 (LANG83 PR4 — overflow-checked arithmetic)

- **`i64_add_ovf` / `i64_sub_ovf` / `i64_mul_ovf` / `i64_neg_ovf`**
  ([LANG83](../../../specs/LANG83-iir-standard-operation-registry.md) PR4).
  WASM has no overflow flag and no `i64` high multiply, so overflow is
  computed from the operands, with no scratch locals (the result is
  recomputed when it is needed twice):
  - add: `((a ^ r) & (b ^ r)) < 0`; sub: `((a ^ b) & (a ^ r)) < 0`;
  - neg: `a == MIN`;
  - mul: `a == -1 && b == MIN` (tested first, because the next check would
    compute `MIN / -1`, which WASM traps on), then
    `a != 0 && (a * b) / a != b`.

  A failing test calls `env.__trap(5)` (`Trap.Overflow`), then
  `unreachable`; the destination is written only after every test passed.
  A module using any checked op imports `env.__trap`.
- `op_support`: all four `Lowered`.
- `tests/lang83_pr1b.rs` runs them on the in-process runtime: exact results at
  the range edges, `Trap.Overflow` one step past them (11 edge cases,
  including `MIN * -1`, `-1 * MIN`, `2^32 * 2^31` and `3_037_000_500²`),
  output before the trap kept, and a destination that aliases an operand.

