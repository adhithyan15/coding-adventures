## Unreleased — 2026-12-26 — LANG108: the I/O builtins are deleted

`putchar`, `getchar`, `print_i64`, `write_i64`, `input_i64`, `input_more`, `input_str` and the `print_str` op are no longer lowered; an unlowered one is refused by the validator. Their host imports (`env.putchar`, `env.getchar`, `env.__write_i64`, `env.__print_str`, `env.__input_*`) are no longer emitted. The registry rows answer `Refused`.

