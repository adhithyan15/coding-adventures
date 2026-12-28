---
category: Compiler / VM / language pipeline
---

# A node count is not the original compile-work recurrence

The first probe-depth pricing correction correctly counted the new probe work,
but its million-node example treated original compile work as nodes plus literal
scalars. Existing Repeat(1,1) computes child work plus one, then the common node
charge adds another one. The example therefore understated B by 333,333.

Independent review caught the error before core changes: Literal contributes2,
333,334 sequences and 333,333 choices add one each, and 333,333 repeats add two
each. B is 1,333,335 and the corrected total is 7,333,337. It still fits the old
ten-million allowance. Correct the spec in a separate commit and retain the
wrong example in history as superseded. Derive exact prices from each original
node recurrence; never infer them from the number of arena nodes alone.
