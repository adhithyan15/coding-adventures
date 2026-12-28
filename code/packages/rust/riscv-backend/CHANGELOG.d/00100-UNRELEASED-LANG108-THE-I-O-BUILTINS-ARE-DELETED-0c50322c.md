## Unreleased — 2026-12-26 — LANG108: the I/O builtins are deleted

`call_builtin` `print_i64`, `putchar` and `getchar` are no longer lowered; every `call_builtin` is a typed `UnsupportedOp`. `RunResult::output`, which only `print_i64` wrote, is removed.

