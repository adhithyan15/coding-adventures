## Unreleased — LANG83 A3 — the core I/O prelude

`core_prelude` holds the shipped IIR definitions of `__prelude_putchar`, `__prelude_write_i64`, `__prelude_print_i64`, `__prelude_print_str`, `__prelude_next_byte`, `__prelude_input_more`, `__prelude_input_i64` and `__prelude_input_str`, written over `host_read_byte` and `host_write_byte`. `input_str` builds its string with `str_concat` because `str_from_bytes` does not exist yet.

