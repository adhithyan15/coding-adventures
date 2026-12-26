## Unreleased — LANG83 A3 — lower_core_io

`lower_core_io` rewrites the rich I/O forms into calls of the core prelude, links only the reached functions, routes `host_read_byte` through the shared input position when a module uses `input_more`, and refuses the reserved `__prelude_` namespace. No engine boundary calls it yet.

