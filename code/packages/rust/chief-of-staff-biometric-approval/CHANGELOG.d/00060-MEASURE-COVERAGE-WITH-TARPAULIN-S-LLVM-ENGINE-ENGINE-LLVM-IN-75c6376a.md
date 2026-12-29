- Measure coverage with tarpaulin's LLVM engine (`--engine llvm`) instead of its
  default ptrace engine. `tests/command_provider.rs` re-executes its own binary
  as the approval helper, and ptrace-based instrumentation patches `int3`
  breakpoints the self-spawned child cannot survive (`SIGILL raised in <pid>`,
  reported as "Failed to run tests"). `-C instrument-coverage` carries no such
  per-process bookkeeping, so the spawn is a non-event and the integration
  target is measured rather than skipped.
