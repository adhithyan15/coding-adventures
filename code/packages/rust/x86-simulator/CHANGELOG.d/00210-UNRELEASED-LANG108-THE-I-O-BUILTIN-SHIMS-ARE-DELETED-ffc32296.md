## Unreleased — 2026-12-26 — LANG108: the I/O builtin shims are deleted

The `putchar`, `getchar` and `print_i64` host shims are gone. `__twig_print_i64` stays for the `io_out` port op, and the host byte shims are unchanged.

