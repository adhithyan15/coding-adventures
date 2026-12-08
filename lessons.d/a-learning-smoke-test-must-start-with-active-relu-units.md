---
category: Testing & coverage
---

# A learning smoke test must start with active ReLU units

The Keras binary classification smoke test drew its initial weights from
global randomness. With seed 45, all hidden Glorot weights were negative.
Both one-hot inputs produced zero after ReLU, so the balanced training set
gave no gradient to the weights and the loss stayed at `ln(2)`.

Pin the test-owned kernels so each input activates hidden features and the
classifier starts with uniform logits. Keep the strict loss decrease check,
and confirm it still fails with optimizer updates disabled.
