## Unreleased — #22950 — a compiled entry runs, and the engine says what ran

- Fix: `execute_with_jit` compiled the entry function and then interpreted it
  anyway (JIT handlers fire only on `call`), so a hot loop in `main` never ran
  compiled. A compiled entry now runs on the backend, after the interpreter's
  load-time module checks (register limit, string ceiling), so both engines
  refuse the same modules.
- Cached code is now dropped when a function of the same name has changed; a
  reused `JITCore` would otherwise run the first module's `main` for the second.
- New: `JITCore::report()` returns `JitReport`, engine-private diagnostics
  (LANG108 §16.3): per function, compiled, compiled and interpreted entries,
  deopts, invalidation, compile time and a typed `RefusalReason`; plus an
  `ExecutionTier` (`compiled` / `partial-jit` / `interpreted` / `not-run`).
- New: `Backend::try_compile_function` returns the reason for a refusal
  (default: `BackendDeclined`). `GenericCirJit` names each of its own.
- `call` is still not lowered, so a function that calls stays interpreted
  (now reported as `UnsupportedOp { op: "call" }`).
