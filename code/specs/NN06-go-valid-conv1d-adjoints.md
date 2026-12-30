# NN06 Go valid Conv1D adjoints

This [#20853](https://github.com/adhithyan15/coding-adventures/issues/20853)
CPU training primitive extends [NN06](NN06-convolution-training-labs.md) with
an arbitrary upstream derivative, an input adjoint and a scalar bias. It
belongs to Go `neural-framework`. A motif detector can reuse one filter at
every window, route a pooling derivative to its winning window, then update
all taps and the bias. An earlier feature layer can consume the input adjoint.

## Public API and arithmetic

`Conv1DValid(input, kernel []float64, bias float64)` computes one feature map.
For input length `N` and kernel length `K`, it returns exactly `Q = N - K + 1`
values. Valid means all windows fit entirely inside the input. Stride is one.
The kernel is in authored order, following NN06's cross-correlation convention.

```text
output[t] = bias + sum(input[t+j] * kernel[j] for j in 0..K-1)
```

`Conv1DValidBackward(input, kernel, upstream []float64)` accepts a length-`Q`
vector of derivatives of a scalar objective with respect to the feature map.
Its `Conv1DGradients` result exposes `Input`, `Kernel`, and `Bias`, with array
lengths `N` and `K`. Backward starts from positive zero, visits positions `t`
in ascending order and accumulates each position across ascending tap `j`.

```text
inputGradient[t+j] += upstream[t] * kernel[j]
kernelGradient[j]  += upstream[t] * input[t+j]
biasGradient       += upstream[t]   // once per output position
```

Forward begins each output at the supplied bias and accumulates taps in
ascending order. Each multiplication and addition rounds separately to
binary64. There is no denormal flushing or division by `Q`. The caller
composes preprocessing, activation, loss, pooling, reduction, and optimizer
rules. Backward has no bias argument because the local adjoints depend only on
input, kernel and the downstream derivative.

## Admission, ownership, and resource bounds

- Require `1 <= K <= N <= 65,536`, `K <= 4,096`, and `Q * K <= 1,048,576`.
  Check the tap budget with integer division before heap allocation or
  floating-point arithmetic. The work is `O(Q*K + N + K)`, and the maximum
  output payload is `65,536 * 8` bytes for forward or `(65,536 + 4,096) * 8`
  bytes for backward, excluding constant overhead and the caller's slices.
- Reject a wrong upstream shape, a non-finite input/tap/bias/derivative, or a
  non-finite product or running sum. `ErrConv1DValid` identifies these failures
  through `errors.Is`. Failure returns a nil forward output or zero
  `Conv1DGradients`, with no partial result.
- Read input slices without changing them. Success returns detached slices.
  Callers coordinate concurrent writes to their own slices. The code requires
  no host capability or new dependency.

Use an independent direct scalar objective and finite differences at each
input, tap and bias coordinate. Test shared accumulation with an asymmetric
kernel, edge and degenerate shapes, sample reuse, very small finite values,
work limits, malformed input shapes, and late overflow. Confirm linearity of
the adjoint under bounded seeded inputs. Fuzz shapes and numerical boundaries
with a bounded work and time budget. Exercise the same Go motif workload as a
caller using the new primitive before and after replacing its inline kernels.

This scope covers a single channel and kernel per call. It introduces no
padded/strided/batched training, model serialization, optimizer, Neural VM
lowering, or device execution.
