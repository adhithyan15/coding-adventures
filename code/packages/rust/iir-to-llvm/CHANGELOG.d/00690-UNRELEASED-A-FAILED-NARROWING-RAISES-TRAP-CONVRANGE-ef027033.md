## Unreleased — a failed narrowing raises `Trap.ConvRange`

- `real_to_int_trunc` / `real_to_int_floor`'s range-check failure block calls
  `@__iir_trap(ptr @__iir_trap_msg.4, …)` instead of `@llvm.trap()`, so the
  program flushes stdout and reports `trap: Trap.ConvRange` ([LANG83](../../../specs/LANG83-iir-standard-operation-registry.md)). A
  module that narrows now collects kind 4 in its trap set, so the runtime
  helper and message global are emitted.

