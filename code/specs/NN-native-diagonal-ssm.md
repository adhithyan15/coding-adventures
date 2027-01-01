# NN Native Diagonal State-Space Transition

The Rust neural graph VM lowers a bounded diagonal recurrence with a scalar
readout to a MatrixIR graph. The caller chooses the executor and supplies an
initial carry for each chunk. Passing the final carry to another chunk
continues that same sequence.

## Profile and bindings

The graph handles eight independent lanes, one to three channels per lane,
and exactly one, four, or eight chronological samples. All bindings use
little-endian, row-major F32. Time is represented by separate sample bindings.

| Binding | Shape | Order |
| --- | --- | --- |
| Initial carry | `[8,D]` | First input |
| Sample | `[8,D]` | One input per time step, earliest first |
| Final carry | `[8,D]` | First output |
| Prediction | `[8,1]` | Second output |

`DiagonalSsmParameters::new` checks and copies the decay and readout vectors
and the readout bias. The vectors have the same width. Every decay is in
`[-0.875,0.875]`. Readout coefficients and bias are in `[-16,16]`. These are
finite domains. `encode_rows` checks the exact element count and the finite
`[-1,1]` domain shared by carry and samples before encoding. Direct graph
consumers enforce the same domain at the execution boundary.

Unused lanes may be padded with zero input and carry. The carry of every lane
is computed independently. With zero padding, a padded lane retains numeric
zero carry and its prediction is the scalar bias.

## Equations and continuation

For channel `j`, compute `next[j] = decay[j] × carry[j] + 0.125 × sample[j]`
using two F32 multiplications and one F32 addition. The separate operations
preserve the rounding points across chunk boundaries. After the last step,
compute `prediction = final_carry × readout + bias` using MatMul and Add.
The graph owns the frozen coefficient words and has no optimizer state.

For an admitted carry and sample, the rounded products stay in
`[-0.875,0.875]` and `[-0.125,0.125]`. Their rounded sum remains in `[-1,1]`,
including at the endpoints. By induction, every continuation carry is in the
same domain. The bounded readout has magnitude at most 64. The explicit
arithmetic is covered by the F32 closure proof and native CPU tests.

The graph exposes typed tensor IDs. The caller owns input admission, dispatch,
readback validation, and the decision to accept both readbacks before advancing
the previous carry. A failed request can retry the same carry and sample bytes.

## Acceptance

Check each width and chunk size, malformed coefficients and bindings, ordered
samples, row padding, explicit carry continuation, and endpoint closure. Replay
all three Erlang-trained models on native CPU with mixed and single-step
partitions. Reject a malformed late result without advancing the carry and
repeat the same request on that CPU executor.
