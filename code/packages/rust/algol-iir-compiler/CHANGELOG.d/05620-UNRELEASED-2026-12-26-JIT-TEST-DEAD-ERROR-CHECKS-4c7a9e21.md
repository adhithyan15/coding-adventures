## Unreleased - 2026-12-26 (JIT tests, #22950)

- Remove the JIT error-slot checks that could no longer fire: `JITCore` returns
  a compiled failure as `Err`, which the tests already reject.
