## 0.1.42 — 2026-08-19 — SIMD widen PR18: i8x16 swizzle/extract_lane_s/extract_lane_u/replace_lane text-form (task #171-173)

### Added

- `SimdOpKind::Swizzle` joins the shared "no immediate beyond the
  opcode byte itself" SIMD dispatch arm (already used for
  `i8x16.add`/etc.) in both the folded and flat instruction encoders.
- `SimdOpKind::ExtractLaneI8x16S`/`ExtractLaneI8x16U` join the
  existing `ExtractLane` arm in both encoders -- same "lane index
  leads in folded form (`(i8x16.extract_lane_s <lane> <v128-expr>)`),
  trails in flat/stream form" shape as `i32x4.extract_lane`, just at
  `i8x16`'s 0-15 lane range instead of `i32x4`'s 0-3.
- New `SimdOpKind::ReplaceLaneI8x16` arm in both encoders: the
  genuinely new shape at the runtime/type level (see `wasm-opcodes`'s
  own CHANGELOG entry), but mechanically the SAME encoding call
  `ExtractLane*` makes -- lane index leads/trails, `encode_instr_list`
  handles the (now two, not one) trailing operand expressions in
  source order regardless of count.
- 3 new encoding tests: `i8x16.swizzle` (folded + flat, no immediate);
  `i8x16.extract_lane_s`/`_u` (folded + flat, lane index leading/
  trailing, covering both ends of the 0-15 range); `i8x16.replace_lane`
  (folded + flat, confirming both operands encode in source order
  around the trailing lane-index byte).

See `code/specs/W13-wasm-simd-v128-first-slice.md`.

