# Native valid single-channel Conv1D

Rust `dsp-conv` builds a MatrixIR graph for a frozen single-channel Conv1D.
`build_valid_conv1d_graph` takes a static input shape, one shared F32 kernel
in tap order, and one F32 bias. The caller supplies a row-major F32 tensor of
shape `[batch, width]` at execution. The graph has one output of shape
`[batch, width - kernel_width + 1]`. A consumer can bind a name to the sole
output's TensorId.

For each batch row and valid output position `i`, start with F32 positive
zero and add `input[row, i+j] * kernel[j]` in ascending tap order. Add the
bias after the last tap. Multiplication and addition are separate MatrixIR
operations, each with F32 rounding. This is the cross-correlation convention
used by neural-network layers. A tap is applied by slicing the input across
axis 1, broadcasting a one-element constant and multiplying. The graph
retains no runtime input bytes and uses no padding or stride other than one.
Runtime input values use the executor's F32 semantics, including nonfinite
values and arithmetic overflow.

## Input and resource checks

Reject zero dimensions or ranks other than two, empty kernels, kernels
wider than the input, more than 256 taps, and nonfinite taps or bias.
Before constructing the graph, use checked arithmetic to reject overflow
or a combined logical tensor storage size over 64 MiB. For batch size
`B`, input width `N`, and kernel width `K`, the graph materializes one
input and `4K + 3` tensors of shape `[B, N-K+1]`. Each of the `K + 2`
one-element constants contributes two tensors to the budget: its literal and
the output of its Const operation. The limit counts each tensor even when
the executor can reuse buffer memory.

The CPU proof runs the result through the public MatrixIR CPU executor and
compares it to a scalar F32 oracle. For input rows `[1,3,-2,4,-1]` and
`[-1,0,2,-3,1]`, taps `[2,-1,0.5]`, and bias `0.25`, the expected
output is `[[-1.75,10.25,-8.25],[-0.75,-3.25,7.75]]`. Also check an
exact-width kernel, batch isolation, F32 accumulation order and malformed
graph requests. Current Metal lacks native MatrixIR Slice execution.
The contract covers forward graph construction and CPU execution.
