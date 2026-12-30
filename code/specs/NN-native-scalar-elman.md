# Native MatrixIR readback for a frozen scalar Elman cell

Rust `neural_graph_vm::elman_forward` builds the forward graph for a
frozen scalar tanh recurrent network. A typed parameter record holds the
F32 input weight, recurrent weight, and bias shared by all steps.

## Inputs, states, and arithmetic

For a positive batch size `B` and fixed length `T`, the caller supplies
`T + 1` row-major F32 columns of shape `[B, 1]`. Supply the explicit
initial state first and one sample column per step in chronological
order. Rows are independent. The builder returns the TensorId of the
initial-state input, the sequence of sample TensorIds, and the sequence
of post-step state TensorIds. Graph output order is chronological and
the final state is its last output.

Each step uses two distinct F32 products, an addition of those products,
a separate addition for the bias, and then tanh:

```text
input_term     = input_weight * x[t]
recurrent_term = recurrent_weight * h[t-1]
h[t]           = tanh((input_term + recurrent_term) + bias)
```

The caller supplies finite inputs and initial states whose arithmetic
intermediates are representable. The executor supplies F32 rounding and
tanh implementation. Compare native backends within an explicit
numerical tolerance. Forward readback uses immutable graph-owned parameter
bytes and leaves executor selection to the caller.

## Admission and scope

Before creating the graph or encoding coefficients, require `1 <= B <=
65,535`, `1 <= T <= 64`, and finite parameters. Each parameter has two
one-element logical tensors for its literal and Const result, plus one
broadcast output shared across all steps. Count each input and every
materialized tensor in the storage budget. The graph contains
`(6*T + 4)*B + 6` F32 elements, at most 64 MiB total, with at most
`5*T + 6` operations. This bounds all per-tensor payloads and pointwise
work. The separate input columns let the execution path use existing
native arithmetic, broadcasts, and tanh.

Qualification checks step order, explicit initial states, no-recurrence
and reversed-sequence controls, malformed dimensions and coefficients,
and native CPU and Metal readback against a scalar reference.
