---
category: Testing & coverage
---

# An hnl-builder bus gathered from several nets into an instance costs one BUF per bit

**What happened.** The Ingot-4 top level came out about 7-8% `BUF` cells (58 of
803 at W=8). Nothing is wrong: `hnl-builder` models an instance port as one
net, so a bus assembled from bits of *several* nets and fed to an instance
input is gathered through one `BUF` per bit, and a value that loops back
through an instance needs one `BUF` per bit as well.

**Why it matters.** Cell budgets, Tiny Tapeout area estimates and exact
cell-count tests include those `BUF`s. A count test that asserts a hand-added
total will be off by the gather width.

**Next time.** Count gathers when budgeting a block. Prefer passing whole nets
across instance boundaries, and assert per-block counts plus the sum identity
(block cells + glue = total) rather than one hard-coded total. A synthesis
step (Yosys) removes the `BUF`s, so report pre- and post-synthesis numbers
separately.
