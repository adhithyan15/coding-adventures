# Native MatrixIR motif CNN

Rust `neural_graph_vm::motif_cnn` builds a frozen forward graph with one
row-major F32 input `[batch, width]` and one F32 probability output
`[batch, 1]`. Each example is a single-channel sequence. A typed filter
holds its taps, convolution bias, and weight in the binary readout. The
builder owns the encoded weights in the resulting graph.

The caller selects `RowPreprocessing::None` or `RowPreprocessing::Center`.
Centering subtracts the arithmetic mean of the full sequence from each
sample of that row. Apply each equal-width filter in supplied tap order
at every valid stride-one position. The position compute is
`sum(input[position + tap] * weight[tap]) + bias`. Take a global maximum
over positions for each filter, apply tanh to each maximum, then compute
the dot product of the activated maxima and the corresponding readout
weights. Add the binary readout bias to obtain `logit`. Compute probability
as `exp(min(logit, 0)) / (1 + exp(-abs(logit)))` with F32 operations.

## MatrixIR lowering

Let `B` be batch size, `N` input width, `F` filter count, `K` tap count,
`Q = N - K + 1`, and `C = F * Q`. Populate the row-major F32 coefficient
matrix of shape `[N, C]`. A tap `t` of filter `f` at position `p` is at
linear element `(p + t) * C + f * Q + p`. Other elements are positive
zero. MatMul yields `[B, C]`. Add a broadcast bias, reshape to
`[B, F, Q]`, and reduce the last axis. Tanh and a second rank-two MatMul
produce the scores for the binary head.

The executor supplies F32 arithmetic and activation implementations.
Require finite runtime samples and representable intermediate values.
Zero-filled coefficients outside a window participate in the dense
MatMul, so a nonfinite sample affects the whole row. CPU and accelerator
activation and accumulation rounding may differ. Numerical parity on
bounded inputs is checked against an independent sliding-window
calculation. The output TensorId is available as `graph.outputs[0]`.

## Admission

Validate before generating coefficient bytes or graph buffers:

- Input rank two, both dimensions in 1 through 65,535, one through four
  filters, equal tap lengths in 1 through `min(N, 64)`, and finite taps,
  filter biases, head weights, and head bias.
- Each tensor at most 16 MiB. The largest tensor has at most
  `max(B*N, N*C, B*C, B*F)` F32 elements.
- At most 64 MiB total logical tensor storage. The bound is
  `B*N + 4*B*C + 2*B*F + 13*B + 2*(N*C + C + F + 3)` F32 elements.
  Centering adds `2*B*N + B`. Both descriptors of every constant count.
- At most 268,435,456 MatMul multiply-accumulate terms across
  `B*N*C + B*F`. Include the zero terms of the dense matrix.

Check these formulas with arithmetic wide enough for untrusted dimension
values. The executor still validates the supplied runtime input buffer.
