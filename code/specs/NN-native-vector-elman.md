# NN Native Vector Elman — fixed-step MatrixIR state readback

A frozen tanh Elman cell consumes one scalar sample per sequence and step.
The vector state has shared weights and biases across all steps. This lowering
uses MatrixIR operations available on native CPU and Metal executors. The caller
owns device selection, parameter conversion, and execution.

## Interface and layout

`neural_graph_vm::vector_elman_forward::build_vector_elman_forward_graph`
takes a batch count `B` (1–65,535), step count `T` (1–64), and borrowed finite
F32 parameter slices. The input weight slice determines state width `H` (1–16).
It contains `H` entries, as does the bias slice. The recurrent weight slice
contains `H²` entries in row-major **source, destination** order. Lowering owns
a little-endian literal copy of each parameter slice.

Every tensor uses contiguous row-major F32 storage. Graph inputs are contiguous
tensor IDs, with the initial state `[B,H]` first, followed by each sample column
`[B,1]` in chronological order. The result supplies the graph, the initial
state ID, the `T` sample IDs, and the `T` post-step state IDs. All post-step
states are graph outputs, with the final state last.

## Arithmetic and limits

For each time step, the graph computes the products
`sample × input_weights` and `previous_state × recurrent_weights` with two
MatrixIR MatMul operators. It adds the two `[B,H]` results, then adds the
bias broadcast to that shape, then applies Tanh. Row `r`, destination `j` thus
uses the dot product over `previous_state[r,i] * recurrent_weights[i,j]`.
Bias broadcasts once and all three constants are shared across steps.

Caller-supplied samples and initial states must be finite and keep the
intermediate products, dot products, and additions finite. MatrixIR supplies
native F32 arithmetic. Backend reduction, contraction, and activation rounding
can vary, so numeric validation uses an absolute tolerance on bounded fixtures.

Before graph allocation, reject invalid dimensions, parameter lengths, and
nonfinite parameters. The graph must fit within 16,777,216 F32 elements
(64 MiB) across all logical tensor descriptors, including inputs, outputs,
temporary values and both descriptors for each constant. The exact element
count is `B*(T + (5*T + 2)*H) + 2*(H*H + 2*H)`. The inputs contribute
`B*(H+T)`, the bias broadcast `B*H`, and each step produces five
`[B,H]` tensors. The logical count bounds representation sizes rather than
predicting backend allocation or peak resident memory.

The two matrix products together require `B*T*(H*H + H)` multiply-add terms,
limited to 33,554,432. Both limits are inclusive. Storage validation precedes work
validation. With positive bounded dimensions, all arithmetic fits in an unsigned
64-bit integer. MatrixIR validation failures propagate as typed builder errors.

## Qualification

Check chronological bindings, an asymmetric recurrence against an independent
scalar oracle, zero recurrence and changed history controls, owned constant bytes,
and each shape/work/storage boundary. Exercise bounded generated shape and
parameter faults. A local device witness replays every state of the owned
two-state trained model through CPU and Metal, with an independent F64
reference and a control that transposes the recurrent matrix.
