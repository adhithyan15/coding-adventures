---
category: Testing & coverage
---

# DenseNetwork MAC budgets must include both gradient passes and hidden deltas

An initial CPU estimate counted the layer forward and weight-gradient products
but missed the hidden-layer delta products and the candidate-finiteness gradient
pass. That undercounted the 256-update linear run by half. Derive one gradient
pass from the actual `DenseNetwork.train_step`: forward products plus weight
gradients plus hidden deltas, then count both passes. For batch 32 and widths
`[8,h,1]`, the per-update count is `2 * 32 * (2 * (8*h + h) + h)`; the linear
`[8,1]` count is 1,024 per update. Multiply by the fixed update count and use
the same per-update value for failure lower and upper bounds. Keep matrix MACs
separate from bias/pointwise work, replay cost, and memory claims.
