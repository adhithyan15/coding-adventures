## 0.1.27 — 2026-08-18 — SIMD widening: i32x4-from-i16x8 family text-form (task #121-124)

### Added

- Both the folded (`encode_flat_instr`) and flat (`encode_stream_instr`)
  SIMD dispatch arms widened further to cover
  `i32x4.extadd_pairwise_i16x8_s`/`_u`, `i32x4.dot_i16x8_s`, and
  `i32x4.extmul_low`/`high_i16x8_s`/`_u` -- same "no immediate beyond the
  opcode byte itself" shape every prior SIMD op in this family has, so no
  new parsing logic, just a wider match-arm pattern list. Verified via a
  dedicated test asserting the real LEB128-encoded sub-opcode bytes:
  `[0xFD, 0x7E]`/`[0xFD, 0x7F]` for `extadd_pairwise_i16x8_s`/`_u` (both
  sub-opcodes are < 128, so SINGLE-byte LEB128 -- unlike every prior
  entry this test file covers, no continuation byte needed), and
  `[0xFD, 0xBA, 0x01]`/`0xBC`/`0xBD`/`0xBE`/`0xBF` for `dot_i16x8_s`/
  `extmul_low_i16x8_s`/`extmul_high_i16x8_s`/`extmul_low_i16x8_u`/
  `extmul_high_i16x8_u` (all >= 128, same 2-byte LEB128 shape as
  `min_s`/`max_u` above).

See `code/specs/W13-wasm-simd-v128-first-slice.md`.

