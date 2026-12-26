## Unreleased — 2026-12-26 — LANG108: an already lowered module still cannot use reserved names

`lower_core_io` returned early for a module with shipped `__prelude_*` functions and no rich form, skipping the reserved-name check. A hand-built module could then `global_store "__prelude_peek"` or import and export reserved names. The early path now checks imports, exports and the module's own functions; only calls of shipped prelude functions are allowed.

