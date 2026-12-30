## 0.1.63 — 2026-08-25 — SIMD PR41: v128.loadN_zero family text-form encoding

### Added

- 2 new `SimdOpKind` variants (`Load32Zero`/`Load64Zero`) joined the
  existing memarg-encoding match arm in both `encode_stream_instr` and
  `encode_flat_instr` alongside `Load`/`Store`/the `load_splat` family
  -- identical `parse_memarg` (align, offset) handling, no explicit
  leading memidx token support (memory 0 only, same scope as
  `v128.load`/`v128.store`). Only the sub-opcode value differs between
  all eight kinds sharing this arm now.
- 1 new unit test:
  `v128_load_zero_family_encodes_the_real_sub_opcodes_with_a_memarg`,
  covering the folded form with an explicit `offset=` attribute for both
  opcodes plus the flat/stream form for one, mirroring
  `v128_load_splat_family_encodes_the_real_sub_opcodes_with_a_memarg`.

