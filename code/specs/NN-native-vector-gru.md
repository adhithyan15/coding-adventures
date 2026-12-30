# NN Native Vector GRU

The Rust neural graph VM lowers a frozen scalar-input GRU cell to native
F32 MatrixIR for a fixed number of steps. Each row is an independent sequence.
The cell starts with a zero hidden state and the graph returns every post-step
state in chronological order. CPU and Metal both consume the logical graph.

## Interface and encoding

`neural_graph_vm::gru_forward` exports `GruForwardParameters`,
`GruGateParameters`, `build_gru_forward_graph`, and
`encode_gru_input_columns`. Batch size `B` is 1–256, step count `T` is 1–16,
and state width `H` is 1–8. The reset gate's input-weight count determines
the width. Reset, update, and candidate each use:

- `input_weights`, `H` entries, in destination order.
- `recurrent_weights`, `H*H` entries, with row `source` and column
  `destination`. The flat offset is `source*H+destination`.
- `biases`, `H` entries, in destination order.

The graph owns a little-endian F32 copy of the coefficients. The caller
supplies exactly `T` distinct `[B,1]` F32 sample tensors, starting with
the earliest step. The encoder accepts flat time-major samples. Sample
`step*B + row` becomes row `row` in the input tensor for `step`. Each
returned payload contains `B` little-endian F32 words. The builder and
encoder reject nonfinite values and magnitudes greater than 2. An
executor caller that bypasses the encoder must enforce the same input
contract. Outputs have row-major shape `[B,H]`.

## Cell equations

For one step, with one sample `x` per row and preceding hidden vector `h`,
the graph evaluates in this order:

```text
r = sigmoid(x*Wr + h*Ur + br)
z = sigmoid(x*Wz + h*Uz + bz)
n = tanh(x*Wn + (r ⊙ h)*Un + bn)
next = (1-z) ⊙ h + z ⊙ n
```

Here `⊙` is elementwise multiplication. The reset gate multiplies source
state channels before the candidate's recurrent matrix product.
The update gate follows [NN11](NN11-gated-recurrent-labs.md). Update zero
retains the old state and update one writes the candidate. For a model
that stores a sigmoid retention gate's coefficients, negate that gate's
input weights, recurrent weights, and biases to convert its real-valued
equation to this update convention.

Each affine calculation uses two MatMul operations. It adds the input
term to the recurrent term, then adds the bias. The sigmoid uses
`exp(min(a,0)) / (1 + exp(-abs(a)))`, so exponent arguments are nonpositive
and the denominator is at least 1. Under the stated bounds the real-valued
state is in [−1,1] and affine preactivations have magnitude at most 22.
Native rounding may differ, so tests use a finite numerical tolerance
for nonspecial values.

## Bounds and qualification

The zero and one matrices and the three broadcast bias vectors are shared
across steps. The graph emits `16 + 32*T` operators and
`3*B*T*(H*H+H)` dense multiply-add terms. At the upper limits this is
528 operators and 884,736 multiply-add terms. The logical F32 words,
including both descriptors per constant, are exactly

```text
B*T + (32*T + 5)*B*H + 6*H*H + 12*H + 4
```

The maximum is 1,063,396 words (4,253,584 bytes). No individual tensor
exceeds 2,048 F32 words. The resource count describes logical graph
storage and work; actual resident memory and time vary by backend.

Qualification covers a hand-computed scalar cell, independent F64 vector
trajectories, observed asymmetry of reset-before and reset-after, an
update-convention control, history, precise bounds and malformed payloads.
CPU and Apple Metal execute all states of the same owned numerical cases.
