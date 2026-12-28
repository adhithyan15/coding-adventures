## 0.1.54 — 2026-08-24 — SIMD widen PR32: f64x2 eq/ne/lt/gt/le/ge text-form (task #211-213)

### Added

- `SimdOpKind::EqF64x2`/`NeF64x2`/`LtF64x2`/`GtF64x2`/`LeF64x2`/`GeF64x2`
  join the shared "no immediate beyond the opcode byte itself" SIMD
  dispatch arm (already used for `EqF32x4`/`AddF64x2`/etc.) in both the
  folded (`encode_stream_instr`) and flat (`encode_flat_instr`)
  instruction encoders -- verified byte-identical at both call sites
  before editing. All six sub-opcodes are looked up by name from
  `wasm_opcodes::SIMD_OPS` (data-driven, via `get_simd_op_by_name`).
  Same as PR30's six entries, all six sub-opcode values are `< 0x80`,
  so each encodes as a SINGLE byte (`[0xFD, byte]`, no continuation
  byte).
- New test:
  `f64x2_cmp_family_encodes_the_real_single_byte_leb128_sub_opcodes`
  (folded and flat forms, all six sub-opcodes).

