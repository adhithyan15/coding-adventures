## 0.1.56 — 2026-08-24 — SIMD widen PR34: f32x4.max/pmin/pmax text-form (task #217-219)

### Added

- `SimdOpKind::MaxF32x4`/`PminF32x4`/`PmaxF32x4` join the shared "no
  immediate beyond the opcode byte itself" SIMD dispatch arm (already
  used for `MinF32x4`/`MulF32x4`/etc.) in both the folded
  (`encode_stream_instr`) and flat (`encode_flat_instr`) instruction
  encoders -- verified byte-identical at both call sites before editing.
  All three sub-opcodes are looked up by name from
  `wasm_opcodes::SIMD_OPS` (data-driven, via `get_simd_op_by_name`).
  All three sub-opcode values (`0xE9`/`0xEA`/`0xEB`) are `>= 0x80`, so
  each encodes as a real 2-byte LEB128 sequence (`[0xFD, byte, 0x01]`),
  same as `f32x4.min` (PR19) before them.
- New test:
  `f32x4_max_pmin_pmax_family_encodes_the_real_two_byte_leb128_sub_opcodes`

