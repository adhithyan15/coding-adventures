## Unreleased — 2026-12-26 — LANG108: rich I/O is lowered at every engine boundary

- New `prepare_module` lowers `print_i64`, `print_str`, `input_i64` and the
  other rich I/O forms onto the core prelude. `compile_source_to_iir[_at]` and
  every `compile_iir_to_*` entry point run it; `LangAotError::CoreIo` is new.
- New `frontend_iir_at` returns what a frontend wrote, before lowering.
- The test harnesses serve only the two host byte functions.

