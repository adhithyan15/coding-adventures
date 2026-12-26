## Unreleased — 2026-12-26 — compiled functions run in VM frames (#23695)

- New `compiled` module: `Activation`, `CompiledStep` and
  `VMCore::register_compiled_function`. A compiled function runs in an
  ordinary frame on the VM's stack, as the entry point or as a callee, and
  yields each `call` to the dispatch loop.
- `CompiledContext::step` counts compiled instructions against
  `max_instructions`, and reserves their destination registers against the
  register-slot budget, as the interpreter does.
- `DispatchCtx` gained the `compiled_fns` field.
