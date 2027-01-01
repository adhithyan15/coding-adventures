### Changed — tiled CPU transpose and single-axis F32 reduction

The CPU executor copies trailing-axis transposes in tiles and visits single-axis
F32 reductions in contiguous lanes. The transpose preserves every element byte
and reductions retain their original accumulation order. Other layouts retain
the coordinate evaluator.

---
