- 0.2.2 (task #95): `encode_data_segment` now writes the real segment-
  mode flag (`1` for a passive segment, `0` + the offset expression for
  active) instead of unconditionally writing `memory_index` then an
  offset expression -- the encoder-side counterpart to
  `wasm-module-parser`'s decode fix. A passive segment round-tripped
  through this encoder before this fix would have silently become a
  bogus active segment with an empty offset expression.

