## Unreleased — 2026-12-26 — LANG108: the I/O builtins are deleted

`putchar`, `getchar`, `print_i64`, `write_i64`, `input_more`, `input_i64`, `input_str` and the `print_str` op are no longer lowered; an unlowered one is a typed refusal, and `lower_core_io` rewrites them onto the host byte ops first. Behaviour change for callers: a missing or malformed `INPUT` number now traps `Trap.ConvRange` (the shared prelude) where it used to read as 0. The registry rows answer `Refused`.

