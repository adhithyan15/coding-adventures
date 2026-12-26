## Unreleased — 2026-12-26 — LANG108: the I/O builtins are deleted

`putchar`, `getchar`, `print_i64`, `write_i64`, `input_i64`, `input_more`, `input_str` and the `print_str` op (with its `__iir_print_str` method) are no longer lowered; an unlowered one is refused by the validator. Compiled classes no longer call `env.BasicRuntime` or `env.BFRuntime.putchar`/`getchar`; `env.BFRuntime.__tape` stays. The registry rows answer `Refused`.

