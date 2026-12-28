## Unreleased — 2026-12-26 — LANG108: the I/O builtins are deleted

`print_i64`, `write_i64`, `putchar`, `getchar`, `print_string`, `input_i64`, `input_more` and `input_str` are gone from the helper table. An unlowered one is a typed `UnsupportedOp` (it was `MalformedInstr` for any unknown helper). The rich rows of `OP_SUPPORT` are `Refused`. `host_read_byte`, `host_write_byte` and the `io_out` port op are unchanged.

