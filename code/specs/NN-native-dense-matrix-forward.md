# NN — Direct native MatrixIR forward lowering for Rust DenseNetwork

Add a direct idiomatic compiler entry point to the existing Rust NN38 library.
`DenseNetwork::lower_forward_to_matrix_ir(batch_rows)` accepts a model already
validated by DenseNetwork construction or the existing NN37 checkpoint loader.
It returns a validated F32 matrix graph, its batch input/output tensor IDs and
the model's checkpoint step. The caller owns data, placement, backend choice
and execution. The library performs no device acquisition, file I/O, training
or changes to the model. This is one native forward increment under
[#20853](https://github.com/adhithyan15/coding-adventures/issues/20853).

## Lowering contract

A row-major F32 input has shape `[batch_rows, input_width]`. The model's
validated input-by-output weight matrix is copied to one F32 MatrixIR constant
per layer. Each bias vector becomes one row with shape `[1, output_width]`.
Encode each scalar as four little-endian bytes. Finite F64 weights and biases
round to F32, with non-finite F32 conversions refused. The verified F64 model
and its step are retained unchanged.

For each layer in checkpoint order, emit these operations against one incoming
matrix. The bias broadcast may follow the matrix product because it is
independent.

1. Rank-two MatMul of the incoming matrix and the layer's weights.
2. Broadcast its bias row to the product shape when there is more than one row.
3. Add the bias to the completed product, preserving the row and output order.
4. Apply elementwise tanh if the layer uses tanh. Linear layers retain the sum.

The output has shape `[batch_rows, output_width]` in the checkpoint's output
order. Only linear and tanh activations are admitted in this first slice.
Return a typed refusal for unsupported activations, out-of-range batch counts,
resource limits or conversion failure. No scalar graph or Neural Graph VM
bytecode is necessary to author this MatrixIR.

The local policy admits 1–16,384 rows, at most 64 layers and widths of 1–16,384.
Bound each emitted tensor at 4,194,304 F32 elements, equivalent to the current
16 MiB executor tensor limit. Before constructing the graph, count the input,
encoded constant and Const output slots, MatMul, broadcast, Add and activation
results. Refuse plans whose summed tensor elements exceed 8,388,608. This
describes the produced graph rather than host or driver total memory usage.

No native-backend equivalence is implied by shape validation. F32 execution
can differ from the framework's F64 computation, including reduction rounding
and activation implementation. Benchmark a fixed workload with explicit
precision criteria and identify the actual executor used.

## Acceptance

Test a non-square multilayer model with distinct weights and biases, operator
and output-column order, one-row broadcast removal, F32 bit layout, checkpoint
immutability, unsupported activations, conversion overflow and boundary refusals.
CPU-only package tests need no GPU. Locally load the owned Go-trained NN37
checkpoint through the Rust validation path and compare the same F32 graph on
native CPU and on an actual Apple Metal device when present. Compare with saved
Go validation predictions at an absolute tolerance of 2e-6 on every row. Report
startup, direct route or fallback, and output parity independently of training.
