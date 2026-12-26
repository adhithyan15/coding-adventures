## v0.2.0 — 2026-08-31 — Intel 4004 global RAM mapping

`global_store` and `global_load` now address the Intel 4004's complete
320-nibble RAM: 256 main-memory characters through `WRM`/`RDM`, followed by
64 status characters through `WR0..3`/`RD0..3`. Register pair P0 is reserved
as the `FIM`/`SRC` address bus only in functions that use RAM.

The new `compile_with_global_slots` entry point accepts a module-wide slot map,
so different functions agree on each global's bank/register/character address.

