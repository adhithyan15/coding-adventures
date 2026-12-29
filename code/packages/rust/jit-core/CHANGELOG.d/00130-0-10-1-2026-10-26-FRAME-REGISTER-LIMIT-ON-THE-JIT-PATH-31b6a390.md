## [0.10.1] — 2026-10-26 (frame register limit on the JIT path)

- **Tests only** (`tests/register_limit.rs`): vm-core 0.32.0 refuses a
  function with more than 65,536 frame registers with
  `VMError::RegisterLimitExceeded` instead of silently dropping the
  65,537th. `GenericCirJit` encodes registers in one byte, so such a
  function is declined (stays interpreted) — and `execute_with_jit` must
  then surface the interpreter's typed error, never `undefined variable`.
  A function at exactly the limit still runs. No code change: the JIT's own
  256-register limit already declines cleanly rather than dropping.

