## 0.1.64 — 2026-08-25 — SIMD PR42: v128.load_extend family text-form encoding

### Added

- 6 new `SimdOpKind` variants (`Load8x8S`/`Load8x8U`/`Load16x4S`/
  `Load16x4U`/`Load32x2S`/`Load32x2U`) joined the existing
  memarg-encoding match arm in both `encode_stream_instr` and
  `encode_flat_instr` alongside `Load`/`Store`/the `load_splat`/
  `load_zero` families -- identical `parse_memarg` (align, offset)
  handling, no explicit leading memidx token support (memory 0 only,
  same scope as `v128.load`/`v128.store`). Only the sub-opcode value
  differs between all fourteen kinds sharing this arm now.
- 1 new unit test:
  `v128_load_extend_family_encodes_the_real_sub_opcodes_with_a_memarg`,
  covering the folded form with an explicit `offset=` attribute for all
  6 opcodes plus the flat/stream form for one, mirroring
  `v128_load_zero_family_encodes_the_real_sub_opcodes_with_a_memarg`.

