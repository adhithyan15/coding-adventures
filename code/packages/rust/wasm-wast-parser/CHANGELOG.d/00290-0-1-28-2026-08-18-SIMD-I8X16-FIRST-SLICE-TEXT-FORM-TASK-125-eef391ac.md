## 0.1.28 — 2026-08-18 — SIMD: i8x16 first slice text-form (task #125-128)

### Added

- Both the folded (`encode_flat_instr`) and flat (`encode_stream_instr`)
  SIMD dispatch arms widened to cover this crate's first `i8x16`-lane-
  width ops: `i8x16.add`/`sub`/`neg` -- same "no immediate beyond the
  opcode byte itself" shape every prior SIMD op in this family has, so
  no new parsing logic, just a wider match-arm pattern list. Verified
  via a dedicated test asserting the real single-byte LEB128-encoded
  sub-opcode bytes (`[0xFD, 0x6E]`/`[0xFD, 0x71]`/`[0xFD, 0x61]` for
  `add`/`sub`/`neg` -- all three are < 128, unlike `i32x4.add`'s own
  `0xAE`, which needs a continuation byte).

See `code/specs/W13-wasm-simd-v128-first-slice.md`.

