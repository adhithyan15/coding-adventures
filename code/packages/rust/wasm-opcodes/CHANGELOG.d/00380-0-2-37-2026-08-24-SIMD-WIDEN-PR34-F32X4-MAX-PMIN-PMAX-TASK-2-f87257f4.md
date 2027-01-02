## [0.2.37] - 2026-08-24 - SIMD widen PR34: f32x4.max/pmin/pmax (task #217-219)

### Added

- 3 new `SIMD_OPS` entries: `f32x4.max` (`0xE9`), `f32x4.pmin` (`0xEA`),
  `f32x4.pmax` (`0xEB`) -- the last 3 opcodes of f32x4's arithmetic
  family, sitting immediately past the already-implemented `f32x4.min`'s
  `0xE8` (PR19) with no gap. 188 SIMD opcodes total, up from 185. Each
  sub-opcode byte fetched live from the SIMD proposal's own
  `BinarySIMD.md` and cross-checked against the already-implemented
  `f32x4.min` entry: `0xE9`/`0xEA`/`0xEB` run contiguously past it,
  confirmed free of collision with every existing `SIMD_OPS` entry.
- 3 new `SimdOpKind` variants: `MaxF32x4`, `PminF32x4`, `PmaxF32x4`.
  `MaxF32x4` mirrors `MinF32x4`'s WASM-spec `fmax` NaN-propagating,
  signed-zero-aware semantics exactly (the exact per-lane transplant of
  this crate's own scalar `f32.max` opcode, `0x97`). `PminF32x4`/
  `PmaxF32x4` are a DIFFERENT, deliberately SIMPLER "pseudo-min"/
  "pseudo-max" shape -- a plain IEEE-754 `<`-based conditional select
  (`pmin(a, b) = b < a ? b : a`, `pmax(a, b) = a < b ? b : a`) with NO
  NaN canonicalization: since IEEE-754 `<` is always `false` when either
  operand is NaN, `pmin`/`pmax` return the FIRST operand `a` UNCHANGED
  whenever either operand is NaN, NOT a canonicalized NaN result the way
  `MinF32x4`/`MaxF32x4` would produce -- the classic point of confusion
  porting real WASM SIMD implementations, deliberately NOT implemented
  by reusing `min`/`max`'s NaN logic.
- Table-size test updated from 185 to 188 entries. New test
  `simd_f32x4_max_pmin_pmax_have_the_real_verified_sub_opcode_values`.

### Added

- 8 new `SIMD_OPS` entries: `i8x16.add_sat_s` (`0x6F`), `i8x16.add_sat_u`
  (`0x70`), `i8x16.sub_sat_s` (`0x72`), `i8x16.sub_sat_u` (`0x73`),
  `i16x8.add_sat_s` (`0x8F`), `i16x8.add_sat_u` (`0x90`),
  `i16x8.sub_sat_s` (`0x92`), `i16x8.sub_sat_u` (`0x93`) -- the
  saturating integer add/sub family, BINARY, same pop-order/lane-count
  shape as the already-implemented `i8x16.add`/`.sub`/`i16x8.add`/
  `.sub`, except the result is CLAMPED to the lane type's range instead
  of wrapped on overflow/underflow. 185 SIMD opcodes total, up from 177.
  Each sub-opcode byte fetched live from the SIMD proposal's own
  `BinarySIMD.md` and cross-checked against every existing `SIMD_OPS`
  entry: `0x6F`/`0x70` sit immediately past `i8x16.add`'s `0x6E` with no
  gap, `0x72`/`0x73` sit immediately past `i8x16.sub`'s `0x71` with no
  gap, `0x8F`/`0x90` sit immediately past `i16x8.add`'s `0x8E` with no
  gap, `0x92`/`0x93` sit immediately past `i16x8.sub`'s `0x91` with no
  gap -- all eight confirmed free of collision with every existing
  `SIMD_OPS` entry.
- 8 new `SimdOpKind` variants: `AddSatI8x16S`, `AddSatI8x16U`,
  `SubSatI8x16S`, `SubSatI8x16U`, `AddSatI16x8S`, `AddSatI16x8U`,
  `SubSatI16x8S`, `SubSatI16x8U`.
- New test: `simd_sat_add_sub_family_has_the_real_verified_sub_opcode_values`
  (all eight sub-opcode values, plus confirming `i8x16.add`/`.sub` and
  `i16x8.add`/`.sub` still resolve to their own unchanged sub-opcodes).
  Table-size test updated 177 -> 185.

