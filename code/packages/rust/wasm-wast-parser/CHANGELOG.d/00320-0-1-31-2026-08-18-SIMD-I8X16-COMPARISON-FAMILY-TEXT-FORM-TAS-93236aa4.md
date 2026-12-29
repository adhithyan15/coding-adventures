## 0.1.31 — 2026-08-18 — SIMD: i8x16 comparison family text-form (task #137-140)

### Added

- Both the folded (`encode_flat_instr`) and flat (`encode_stream_instr`)
  SIMD dispatch arms widened to cover `i8x16`'s own comparison family:
  `i8x16.eq`/`ne`/`lt_s`/`lt_u`/`gt_s`/`gt_u`/`le_s`/`le_u`/`ge_s`/
  `ge_u` -- same "no immediate beyond the opcode byte itself" shape
  every prior SIMD op in this family has, so no new parsing logic, just
  a wider match-arm pattern list. Verified via a dedicated test
  asserting the real single-byte LEB128-encoded sub-opcode bytes
  (`[0xFD, 0x23]` through `[0xFD, 0x2C]` -- all ten are < 128, same
  single-byte shape as `i16x8`'s own comparison family).

See `code/specs/W13-wasm-simd-v128-first-slice.md`.

