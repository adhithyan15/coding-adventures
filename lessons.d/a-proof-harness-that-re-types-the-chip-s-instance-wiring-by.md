---
category: Testing & coverage
---

# A proof harness that re-types the chip's instance wiring by hand cannot see a fault in the chip's own wiring: cut the real top instead

ingotg1-proofs (GPU00 G1-09) checked the lane against `lane_step` on `ig1_pipe`, a harness whose
instance wiring was copied from `build_top` by hand. Planting a fault in `build_top` itself (the
`mset` and `mnot` lines crossed, lane `k` given another lane's `x`, a `lane_id` constant off by one)
left every row green, because the harness had its own, correct copy of the wiring. The fix is to
make the claim on a cut of the real top (`cutnet::cut`, keep the flops of the front end and one
lane, free the counters' flop outputs), and to add a test that plants each wiring fault in a
rebuild of the top (one that is asserted equal to the real chip when unfaulted) and requires it to
be rejected. A control must break the object the row is about, not a sibling copy of it.
