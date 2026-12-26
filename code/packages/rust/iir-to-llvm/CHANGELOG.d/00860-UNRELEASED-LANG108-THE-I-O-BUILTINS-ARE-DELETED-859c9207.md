## Unreleased — 2026-12-26 — LANG108: the I/O builtins are deleted

`putchar`, `getchar`, `print_i64`, `write_i64`, `input_more`, `input_i64`, `input_str` and the `print_str` op are no longer lowered; an unlowered one is a typed refusal. The `@__print_i64`/`@__print_str`/libc `putchar`/`getchar`/`__twig_input_*` declarations, the module-local `@__iir_write_i64` and the Windows binary-stdout constructor (the host byte runtime sets binary mode itself) are removed. The registry rows answer `Refused`.

