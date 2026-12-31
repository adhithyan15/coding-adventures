# Bounded native F32 LSTM forward and state readback

The Rust `neural-graph-vm::lstm_forward` module lowers a frozen, fixed-step
LSTM into MatrixIR using [NN11](NN11-gated-recurrent-labs.md) semantics.
Samples are scalar. Recurrence weights and biases are shared across time.
The zero-state builder starts each row at an all-zero cell and hidden state.
The continuation builder accepts those states from the caller.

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

## Explicit continuation

`build_lstm_continuation_graph(batch, steps, parameters)` accepts the same
batch, step, width, and coefficient limits. Its `forward` graph adds two
row-major F32 `[batch,H]` inputs, named `initial_cell` and `initial_hidden`,
before the chronological scalar sample columns. Index `row*H + channel`
identifies the same state component at every chunk boundary. The
`next_cell` and `next_hidden` bindings name the final existing cell and
hidden outputs. The output order still contains every interleaved
per-step cell and hidden pair. These two bindings add no graph operations,
tensors, or output copies.

`encode_initial_state(cell, hidden)` on the validated continuation
descriptor checks that both arrays have `batch*H` words. It accepts
finite cells in [−16,777,216, 16,777,216] and finite hidden values in
[−1, 1]. It returns cell then hidden as exact little-endian F32
words, including signed zero. Supplying bytes directly carries the
same length and value contract. State validity is checked by the host
encoder before dispatch. MatrixIR describes the layout and dependency
order.

Continuation bounds the readout tanh argument to [−10, 10], leaving
the raw cell untouched. The mathematical tanh at 10 differs from
one by less than `2^-25`, so larger arguments already round to one
in binary32, with symmetric behavior at the negative endpoint.
This bounds the argument on native executors whose tanh can overflow
internally for a very large finite argument. Continuation also caps
the nonnegative write and forget coefficients at one and bounds the
candidate and exposed hidden results to [−1, 1]. These operations
preserve the mathematical codomains even if native approximations
overshoot by a rounding unit. Neither readout bound applies to the
raw persistent cell. For the raw
cell, the admitted limit is `2^24`. Multiplication by a forget gate
in [0, 1] keeps the retained term within this limit, and the new
write has magnitude at most one. The exact sum is therefore bounded
by `2^24 + 1`. At the positive endpoint this integer lies halfway
between the binary32 values `2^24` and `2^24 + 2`. Round-to-nearest,
ties-to-even selects `2^24`. The same holds for the negative
endpoint. The separate F32 products and sum can therefore stay
within the input domain under those rounding and activation bounds
for arbitrarily many bounded chunks. Ordinary F32 rounding can
absorb small writes at large cell magnitudes.

On success, a caller can use the two final state bindings as the
next chunk's two initial inputs without reinitialization or a
precision conversion. The caller owns this state. A caller that
needs retryable execution accepts both outputs together after its
dispatch and readbacks succeed, then advances its sample position.
This graph builder owns neither dispatch nor commit of caller
state. The existing zero-state entry points, graph layout, and
coefficient data are independent of the continuation entry point.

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
and, for a zero start, the cell magnitude at most the number of elapsed steps. Separate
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

Continuation adds `2BH` input words for the state, two bounded
readout constants and their broadcasts, one negation for the lower
unit bound, and eight elementwise bound operations per step.
Its total is `25 + 51T` operations (at most 841). Logical storage is
`BT + BH(51T+11) + 8H(H+2) + 8` F32 words, at most 1,698,440
words or 6,793,760 bytes. Affine MACs and invocation dimensions
use the same limits as the zero-state graph.
