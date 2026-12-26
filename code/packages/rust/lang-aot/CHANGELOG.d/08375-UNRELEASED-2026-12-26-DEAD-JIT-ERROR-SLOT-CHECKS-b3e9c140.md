## Unreleased - 2026-12-26 (JIT failures arrive as `Err`, #22950)

- `run_mccarthy_on_jit` and `run_macsyma_on_jit` no longer read the backend's
  error slot after the run: `JITCore` drains it and returns `Err`, so the
  check could not fire.
- The compiled peek test makes its result an integer with `or` before
  returning it, and checks that returning a host builtin's result directly is
  refused (`ReturnKindMismatch`).
