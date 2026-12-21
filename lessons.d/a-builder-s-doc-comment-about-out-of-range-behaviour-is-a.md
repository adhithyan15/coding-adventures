---
category: Testing & coverage
---

# A builder's doc comment about out-of-range behaviour is a claim to test, not a specification to model

`hnl_bricks_comb::mux_tree` documents that for a non-power-of-two `n` "a select value `>= N` returns the
**last** input (it clamps to `N - 1`)".  Writing the B1a model from that sentence would have produced a
claim the netlist falsifies: for `n = 6` the tree, level by level, sends select 6 (`0b110`) to input 4, not
5.  The comment holds for `n = 3` and `n = 5` and fails for `n = 6`.

What to do instead: before modelling a region the builder only *describes* (out-of-range selects, don't-care
inputs), run the description against the netlist over the whole region.  If it does not hold everywhere,
either state a smaller domain honestly (register only the sizes where every input has one meaning, as
`mux-tree` does with powers of two) or fix the builder; never write the model to the comment and never narrow
the claim with an `Env` to hide the gap (that is a constrained equivalent, which conform row 5c counts).
