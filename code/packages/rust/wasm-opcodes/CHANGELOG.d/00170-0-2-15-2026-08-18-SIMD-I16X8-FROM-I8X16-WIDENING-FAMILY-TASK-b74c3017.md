## [0.2.15] - 2026-08-18 - SIMD: i16x8-from-i8x16 widening family (task #147-149)

### Added

- 6 new `SIMD_OPS` entries -- `i16x8`'s own widening family, mirroring
  the already-implemented `i32x4`-from-`i16x8` widening family one
  lane width down, closing the last remaining gap between `i16x8` and
  `i8x16`'s coverage: `i16x8.extadd_pairwise_i8x16_s` (`0x7C`),
  `extadd_pairwise_i8x16_u` (`0x7D`), `extmul_low_i8x16_s` (`0x9C`),
  `extmul_high_i8x16_s` (`0x9D`), `extmul_low_i8x16_u` (`0x9E`),
  `extmul_high_i8x16_u` (`0x9F`) -- 75 SIMD opcodes total, up from 69.
  Unlike the `i32x4`-from-`i16x8` family, there is no
  `i16x8.dot_i8x16_s` -- WASM SIMD does not define a dot-product for
  this lane-width pair, so this family is 6 ops, not 7. Each
  sub-opcode byte fetched live from the SIMD proposal's own
  `BinarySIMD.md` and cross-checked against the already-implemented
  `i8x16.add` (`0x6E`)/`i16x8.mul` (`0x95`)/`i16x8.avgr_u` (`0x9B`)/
  `i32x4.dot_i16x8_s` (`0xBA`)/`i8x16.popcnt` (`0x62`)/
  `i32x4.extadd_pairwise_i16x8_s` (`0x7E`) entries (all six matched
  exactly).
- `SimdOpKind::ExtaddPairwiseI8x16S`/`ExtaddPairwiseI8x16U`/
  `ExtmulLowI8x16S`/`ExtmulHighI8x16S`/`ExtmulLowI8x16U`/
  `ExtmulHighI8x16U`.

See `code/specs/W13-wasm-simd-v128-first-slice.md` and the `wasm-
conformance` crate's own CHANGELOG entry for the newly-vendored
`simd_i16x8_extadd_pairwise_i8x16.wast`/`simd_i16x8_extmul_i8x16.wast`
corpus files this widening unblocks.

