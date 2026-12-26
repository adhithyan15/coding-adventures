## Unreleased — 2026-12-26 — LANG108: the runner grants one byte sink

The runner registers no output builtin. It lowers the module with
`lower_core_io` and gives the VM a bounded `ByteOutput`. A non-integer `putchar` argument is refused by the prelude.

