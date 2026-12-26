## Unreleased — 2026-12-26 — LANG108: `BasicCirJit` does no I/O

Removed its `PRINT_I64` / `INPUT_I64` opcodes and `DEFAULT_OUTPUT_CAP`.
`BasicCirJit::new` now takes the step counter, error slot and step cap.

