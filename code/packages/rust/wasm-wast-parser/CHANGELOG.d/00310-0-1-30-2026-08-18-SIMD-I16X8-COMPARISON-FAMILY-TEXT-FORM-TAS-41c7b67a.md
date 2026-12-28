## 0.1.30 — 2026-08-18 — SIMD: i16x8 comparison family text-form (task #133-136)

### Added

- Both the folded (`encode_flat_instr`) and flat (`encode_stream_instr`)
  SIMD dispatch arms widened to cover `i16x8`'s own comparison family:
  `i16x8.eq`/`ne`/`lt_s`/`lt_u`/`gt_s`/`gt_u`/`le_s`/`le_u`/`ge_s`/
  `ge_u` -- same "no immediate beyond the opcode byte itself" shape
  every prior SIMD op in this family has, so no new parsing logic, just
  a wider match-arm pattern list. Verified via a dedicated test
  asserting the real single-byte LEB128-encoded sub-opcode bytes
  (`[0xFD, 0x2D]` through `[0xFD, 0x36]` -- all ten are < 128, unlike
  `i16x8.add`/`sub`/`mul`/`neg`'s own sub-opcodes, all >= 128).

See `code/specs/W13-wasm-simd-v128-first-slice.md`.

