## [0.2.6] - 2026-08-18 - SIMD widening: i32x4 arithmetic + comparison family (task #113-117)

### Added

- 12 new `SIMD_OPS` entries widening the first slice's `i32x4` lane
  coverage: `i32x4.mul`/`neg`/`sub` (joining the already-implemented
  `add`) and the full comparison family `ne`/`lt_s`/`lt_u`/`gt_s`/
  `gt_u`/`le_s`/`le_u`/`ge_s`/`ge_u` (joining `eq`) -- 17 SIMD opcodes
  total, up from 5. Each sub-opcode byte fetched live from the SIMD
  proposal's own `BinarySIMD.md` and cross-checked against the already-
  implemented `i32x4.eq` (`0x37`)/`i32x4.add` (`0xAE`) entries (both
  matched exactly), same verification discipline as the original 5.
- `SimdOpKind::Neg` -- the first UNARY kind (pops one `v128`, pushes
  one), unlike every other kind so far (all binary, pop two push one).

See `code/specs/W13-wasm-simd-v128-first-slice.md` and the `wasm-
conformance` crate's own CHANGELOG entry for the newly-vendored
`simd_i32x4_arith.wast`/`simd_i32x4_cmp.wast` corpus files this widening
unblocks.

