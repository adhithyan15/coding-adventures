# Bounded native F32 LSTM forward and state readback

The Rust `neural-graph-vm::lstm_forward` module lowers a frozen, fixed-step
LSTM into MatrixIR using [NN11](NN11-gated-recurrent-labs.md) semantics.
Samples are scalar and each row begins with an all-zero cell and hidden
state. Recurrence weights and biases are shared across time.

## Typed inputs and outputs

`build_lstm_forward_graph(batch, steps, parameters)` accepts
`1 ≤ batch ≤ 256`, `1 ≤ steps ≤ 16`, and a hidden width `1 ≤ H ≤ 8`.
Width is inferred from the input gate's weight vector. The input (write),
forget, candidate and read (output) gates each contain `H` scalar input
weights, an `H×H` source-major recurrent grid, and `H` biases. For a
grid, index `source*H + destination` is the weight from that previous
hidden channel to the destination. All weights, biases and samples must
be finite in [−2, 2]. Gate shapes and coefficient ranges are validated
before graph allocation. The returned graph owns its constants.

`encode_lstm_input_columns` validates the exact `steps × batch` sample
count and value domain. Flat sample `t*batch + row` is the little-endian
F32 element for row `row` of chronological column `t`, each shaped
`[batch,1]`. Callers providing bytes directly must satisfy that contract.
`LstmForwardGraph` exposes chronological sample IDs, cell IDs and hidden
IDs. Each state is a row-major F32 `[batch,H]` tensor. Graph output order
is interleaved `c[0], h[0], c[1], h[1], …`.

## Native graph arithmetic

At step `t`, each affine gate sums its scalar input product and the hidden
projection first, followed by its bias. Every gate uses `h[t−1]`.

```text
i[t] = sigmoid(affine(input,     x[t], h[t−1]))
f[t] = sigmoid(affine(forget,    x[t], h[t−1]))
g[t] = tanh(   affine(candidate, x[t], h[t−1]))
o[t] = sigmoid(affine(read,      x[t], h[t−1]))
c[t] = f[t] * c[t−1] + i[t] * g[t]
h[t] = o[t] * tanh(c[t])
```

Multiplications in the last two equations are componentwise. The recurrent
cell carries the unsquashed `c[t]`. The read gate scales only the
exposed hidden state. There are no same-step updates between gates and
no edges from the cell directly into a gate. Stable sigmoid uses
`exp(min(logit,0))/(1+exp(-abs(logit)))`; exponentials receive only
nonpositive arguments. The mathematical hidden magnitude is at most one
and the cell magnitude at most the number of elapsed steps. Separate
affine and state operations preserve their stated order, subject to the
executor's arithmetic within each operation. CPU and Metal comparisons
use an explicit numerical tolerance.

The pure builder does not select an executor or issue a request. The
graph uses native rank-two F32 constants, broadcasts, matmuls, and
elementwise operations supported by both the CPU and Metal profiles.

## Static resources

Each of four gates emits three constant operations and one broadcast.
The zero and one constants each add a constant and a broadcast. Each
step adds 16 affine operations, 21 sigmoid operations, one candidate
tanh, three cell-update operations and two hidden-readout operations.
Total operations are `20 + 43T`, at most 708.
Affine matmuls take `4 B T H (1+H)` MACs, at most 1,179,648.

Logical storage includes every input, intermediate and output descriptor.
A literal and its materialized constant count separately. In F32 words
the ledger is `BT + BH(43T+6) + 8H(H+2) + 4`, at most 1,426,052
words or 5,704,208 bytes. All products are bounded by the three
dimension limits before constructing a graph.
