## Unreleased — 2026-12-26 — LANG108: rich I/O is refused by the JIT table

`print_i64`, `putchar`, `write_i64` and `print_str` are `Refused`: they are
lowered to the core prelude before an engine runs.

