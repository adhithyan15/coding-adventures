## 0.1.33 — 2026-08-18 — SIMD: i16x8 abs/min/max/avgr_u text-form (task #144-146)

### Added

- Both the folded (`encode_flat_instr`) and flat (`encode_stream_instr`)
  SIMD dispatch arms widened to cover `i16x8`'s own "arith2" family:
  `i16x8.abs`/`min_s`/`min_u`/`max_s`/`max_u`/`avgr_u` -- same "no
  immediate beyond the opcode byte itself" shape every prior SIMD op
  in this family has, so no new parsing logic, just a wider match-arm
  pattern list. Verified via a dedicated test asserting the real
  2-byte LEB128-encoded sub-opcode bytes (`[0xFD, 0x80, 0x01]`,
  `[0xFD, 0x96, 0x01]` through `[0xFD, 0x99, 0x01]`, `[0xFD, 0x9B,
  0x01]` -- all six are >= 128, unlike `i8x16`'s own arith2 family,
  all < 128).

See `code/specs/W13-wasm-simd-v128-first-slice.md`.

