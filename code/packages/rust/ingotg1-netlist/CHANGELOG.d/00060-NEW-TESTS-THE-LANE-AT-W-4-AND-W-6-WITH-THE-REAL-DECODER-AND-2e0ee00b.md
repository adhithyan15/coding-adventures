- New tests: the lane at `W = 4` and `W = 6` with the real decoder and `done_gate`, a
  multi-cycle program from reset, reset of all flops, P1 distinctness bitset, `cond` at
  `W = 4/6`, `lanes` in {2, 4} only (also in `lane_id_const` and `lane_module`), module name
  carrying the lane count, budget bounds against the real counts, `ForcingMissing` exact failing
  fields. The control-line contract of `lane` is documented. GPU00 sections 3.2a, 3.4 and 6.2
  updated (op encoding, brick crate paths, measured counts).

### Fixed in review

