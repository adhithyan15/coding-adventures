# Native F32 product-gated causal Conv1D

This layer applies two independently weighted native
[causal affine Conv1D filters](NN-native-causal-dilated-conv1d.md)
to the same time series. It multiplies their activated outputs elementwise
and applies a pointwise affine readout. The graph owns its frozen
coefficients; the caller supplies only samples and chooses an executor.

## API and shapes

`neural_graph_vm::causal_conv1d::build_gated_causal_conv1d_graph(B, T, parameters)`
returns a checked MatrixIR graph with chronological lists of input,
prediction, and gate tensor IDs. `parameters` borrows the shared input and
output channel counts, tap count and dilation; separate value and gate
weights and biases; and readout gain and bias. Filters share a geometry,
but each owns a separate sequence of coefficients in the rendered graph.

The shape domain is `B=1..=256`, `T=1..=32`,
`I,O,K,D=1..=8`. Each filter has `K*I*O` weights with
row-major layout `[tap, input channel, output channel]`, oldest
tap first, and `O` bias values. The readout has `O` gains and
`O` biases, one pair per output channel. Every coefficient must be a
finite F32 in `[-32, 32]` even when its tap is unreachable. The
builder checks dimensions, lengths and values before generating tensors
and returns `CausalConv1dError` for invalid input or graph.

There are exactly `T` external F32 inputs of shape `[B,I]`.
Use the existing `encode_causal_conv1d_inputs` for finite `[-32,32]`
samples stored as contiguous `[B,T,I]` F32 values. Graph outputs
are all `T` predictions followed by all `T` gate values, each
chronological and of shape `[B,O]`. The gate exposes activation
values before multiplication with the value branch.

## Arithmetic and causal routing

Each affine branch starts with its own bias. A tap with lag
`(K-1-tap)*D` contributes its input-channel dot product at time
`time-lag` only if that time is nonnegative. Rows represent batch
examples throughout; the graph never mixes examples. The affine lowering
preserves the base primitive's oldest-to-current tap accumulation.
For each output coordinate, with affine values `a` and `z`, the graph
computes

```text
gate = Exp(Min(z, 0)) / (1 + Exp(-Abs(z)))
activated = Tanh(Min(Max(a, -10), 10))
prediction = ((activated * gate) * gain) + bias
```

Both exponential arguments are nonpositive, so large finite logits
cannot overflow an exponential. Native exponentiation and underflow
follow the chosen executor's F32 behavior. The tanh-domain guard keeps
that operation in the interval [−10, 10] on every executor. Clamping at
the endpoints preserves the rounded real F32 tanh: for `|a|>=10`,
`1-tanh(|a|) <= 2/(exp(20)+1) < 4.13e-9 < 2^-25`,
the half-gap below one. The computed hardware approximation still
uses the backend's F32 implementation. Readout operations are
separate MatrixIR Mul and Add nodes. Backends may differ in F32
rounding inside MatMul and in the low bits of Tanh, Exp and Div.
The graph contains only Const, MatMul, Add, Tanh, Abs, Neg, Exp, Min, Max,
Div and Mul. It does not select a device or configure fallback.

## Bounds

Let `R = 1 + min(K-1, floor((T-1)/D))` be the count of reachable taps
and `A = sum(j=0..R-1, T-j*D)` the number of active timestep/tap pairs.
There are `2R + 8 + 4A + 13T` operations, at most 1,352, and both
sets of MatMuls perform a total of `2*B*I*O*A` multiply-accumulate
terms, at most 7,471,104. The graph describes at most 11,280,384 bytes
of F32 tensors, counting literal bytes and their value descriptors
separately, and each tensor holds at most 8,192 bytes.
