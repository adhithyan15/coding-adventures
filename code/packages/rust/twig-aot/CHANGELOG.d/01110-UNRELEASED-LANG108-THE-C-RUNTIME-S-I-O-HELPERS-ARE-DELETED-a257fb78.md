## Unreleased — 2026-12-26 — LANG108: the C runtime's I/O helpers are deleted

`__twig_write_i64`, `__twig_putchar`, `__twig_getchar`, `__twig_print_string`, `__twig_input_more`, `__twig_input_i64` and `__twig_input_str` are removed: no back end calls them. `__twig_print_i64` (the `io_out` port op) and the `__twig_host_*` byte helpers remain. The heap byte-I/O smoke tests write through `host_write_byte`.

