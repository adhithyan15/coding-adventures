## Lower a fixed causal decoder block to native MatrixIR

- Lower one bounded F32 causal head, residual post-normalizers, feed-forward
  block, and logit readout with explicit tensor bindings.
- Isolate excluded key scores and values before softmax and context reduction.
- Check typed parameter and feature bounds and exercise independent numerical
  and exact prefix-isolation controls.
