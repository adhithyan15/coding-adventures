## 0.1.53 — 2026-08-24 — SIMD widen PR31: f64x2 neg/sqrt/add/sub/mul/div text-form (task #208-210)

### Added

- `SimdOpKind::NegF64x2`/`SqrtF64x2`/`AddF64x2`/`SubF64x2`/`MulF64x2`/
  `DivF64x2` join the shared "no immediate beyond the opcode byte
  itself" SIMD dispatch arm (already used for
  `NegF32x4`/`AddF32x4`/etc.) in both the folded
  (`encode_stream_instr`) and flat (`encode_flat_instr`) instruction
  encoders -- verified byte-identical at both call sites before
  editing. All six sub-opcodes are looked up by name from
  `wasm_opcodes::SIMD_OPS` (data-driven, via `get_simd_op_by_name`).
  Same as PR29's five entries, all six sub-opcode values are `>= 0x80`,
  so each encodes as a real 2-byte LEB128 sequence.
- New test:
  `f64x2_arith_family_encodes_the_real_two_byte_leb128_sub_opcodes`
  (folded and flat forms, all six sub-opcodes).

