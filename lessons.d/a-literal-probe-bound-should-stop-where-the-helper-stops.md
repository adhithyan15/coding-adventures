---
category: Compiler / VM / language pipeline
---

# A literal probe bound should stop where the helper stops

The first singleton-literal-view price reused original full subtree depth as a
bound for new probes. It was safe but needlessly quadratic on a million-node
Seq/Choice/Repeat tree: each real view stops at the first opaque Repeat, while
full depth counts all content below it. The first full BUILD exposed the refusal
in a stack-safety fixture. Raising that fixture's allowance was only diagnostic.

After original tree/depth/work/byte admission, reuse the exhausted depth buffer
for exact Seq-only probe depth: one at a Literal or opaque terminal; checked one
plus child depth for a singleton Seq. Compute it in the already prepaid E pass,
reading both values in one child-edge visit. Do not add a hidden pass, vector or
recognition cache. Include the terminal visit in R, and keep checked repetition
copy prices in E. The original ten-million fixture then fits without weakening
its finite allowance. Retain the failed qualification and superseded diagnostic
workaround, test exact opaque prices and an owned omitted-terminal fault, and
requalify the corrected source independently.
