## Unreleased - narrow-width constant folding (#21512)

- Fix: `CIROptimizer`'s constant folder computed integer results with plain
  i64 arithmetic, so a narrow op over two literals (`add_u8 200, 100`,
  `sub_u8 0, 1`, `shl_u8 1, 8`) folded to 300 / -1 / 256 although the same
  instruction, compiled, masks to 44 / 255 / 0.  Folded results are now reduced
  modulo 2^width (u4/u8/u16/u32), matching `MASK_WIDTH` and vm-core's
  `mask_result`.  `u4` is now a recognised type suffix for folding.

