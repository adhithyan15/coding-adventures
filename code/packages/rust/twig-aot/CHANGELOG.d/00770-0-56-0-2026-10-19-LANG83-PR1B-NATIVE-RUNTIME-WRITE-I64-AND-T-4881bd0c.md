## [0.56.0] — 2026-10-19 (LANG83 PR1b — native runtime `write_i64` and `trap`)

- **`__twig_write_i64(int64_t)`** — decimal, no newline, on the same `stdout`
  `FILE*` as `__twig_print_i64`/`__twig_putchar`/`__twig_print_string`; it does
  not flush per call (every exit path flushes).
- **`__twig_trap(int32_t kind_id)`** (noreturn) — the native end of
  [LANG83](../../../specs/LANG83-iir-standard-operation-registry.md)'s `trap`
  and of the floor-division traps: `fflush(stdout)` first, then
  `trap: <kind>` on stderr, then `abort()`. Kind names come from a C table
  indexed by the stable `exception_kind::trap_kind_id`.
- Tests: `runtime_trap_kind_table_matches_exception_kind` pins the C table to
  the Rust one; `lang83_floor_ops_write_i64_and_trap_run_natively` (Linux)
  compiles an IIR module with `write_i64`, `putchar`, both floor ops and a
  `1 // 0`, runs it, and asserts stdout `-4 1` survived the trap and stderr
  names `Trap.DivZero`.

