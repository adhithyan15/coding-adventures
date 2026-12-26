## Unreleased — 2026-12-26 — LANG108: the VM has no I/O builtin

- Removed the `print`, `print_str`, `print_i64`, `write_i64` and `putchar`
  builtins and the `print_str` op handler. A module that reaches the VM with
  one is refused with `UnknownOpcode`; `op_support` reports them `Refused`.
- The only I/O is `host_read_byte` / `host_write_byte` over injected streams.

