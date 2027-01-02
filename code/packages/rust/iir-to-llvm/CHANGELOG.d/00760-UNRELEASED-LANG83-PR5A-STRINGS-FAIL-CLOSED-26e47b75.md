## Unreleased — LANG83 PR5a — strings fail closed

- A folded out-of-range `str_index` or `str_slice` raises `Trap.Bounds` through the module's own `@__iir_trap` (flush, then `trap: Trap.Bounds` on stderr), not `@llvm.trap` (SIGILL, buffered output lost). The runtime path already calls `twig_runtime.c`'s helpers, which now raise `Trap.Bounds` themselves.
- `@__twig_str_concat` is declared and called with a third argument, the module's string ceiling (`IIRModule::str_ceiling`); the helper raises `Trap.Overflow` past it. A literal concat whose result would exceed the ceiling is not folded, so the trap happens at run time.
- Tests: `e4_string_literal_index_out_of_bounds_traps` now requires `@__iir_trap(@__iir_trap_msg.1, …)`; new `e4_string_literal_slice_out_of_bounds_traps_bounds` and `a_literal_concat_past_the_ceiling_is_a_runtime_call_with_the_ceiling`.

