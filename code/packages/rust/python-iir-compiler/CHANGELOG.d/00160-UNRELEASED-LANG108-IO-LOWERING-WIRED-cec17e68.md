## Unreleased — 2026-12-26 — LANG108: the runner grants one byte sink

The runner registers no output builtin. It lowers the module with
`lower_core_io` and gives the VM a bounded `ByteOutput`. The step budget adds 1,024 per output form for the prelude's digit loop.

