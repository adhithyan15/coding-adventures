---
category: Testing & coverage
---

# A normalization affine gradient must be weighted before an axis reduction

For `y = gamma * z + beta`, the normalized-input gradient is not generally
`gamma * inv_std * (g - mean(g) - z * mean(g*z))`. That factorization is valid
for BatchNorm's per-feature batch reduction because one `gamma[j]` is constant
over the rows being reduced. It is not valid for LayerNorm: `gamma[j]` varies
across the same feature axis being reduced.

For LayerNorm, form `q = gamma * g` elementwise first, then compute
`dx = inv_std * (q - mean(q) - z * mean(q*z))` within each row. The affine
parameter gradients still sum `g*z` and `g` across rows for each feature.

An independent NN60 audit found this after an earlier contract review had
passed. With `x=[[0,-4],[2,0]]`, `gamma=[2,-1]`, `beta=[1/2,-1/4]`,
`eps=105/16`, and upstream `[[1,2],[-1,3]]`, the first LayerNorm input
gradient is `840/2197` (about `0.3823395539`). Factoring the vector weight
outside the feature reductions gives `-420/2197` instead. The corrected
analytic values match coordinate-wise central differences.

When reviewing a derivative formula, keep affine weights unequal across the
reduced axis and use nonuniform upstream gradients. Compare every input,
weight, and bias coordinate to an independently derived oracle and finite
differences, even when a prior review approved the formula. A uniform weight
fixture can hide an incorrect factorization.
