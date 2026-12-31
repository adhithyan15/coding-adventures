# NN11 Explicit-state forward GRU step in MatrixIR

The Rust Neural Graph VM can lower the forward part of the bounded NN11
GRU step independently. It accepts the input and preceding hidden state
for each row of a batch. The caller supplies the reset, update and
candidate coefficients for every call. The single output is the next
hidden state.

The forward and adjoint lowerers share the same reset-before,
update-as-write calculation. The existing adjoint graph retains its
serialized bytes and bindings. The frozen scalar-input multi-step
lowerer also retains its interface.

## Bindings and admission

The first two inputs are `samples` [B,I] and `previous_state` [B,H].
The remaining nine inputs are the input weights [I,H], recurrent weights
[H,H] and bias [1,H] for each of reset, update and candidate, in that
order. The output is `next_state` [B,H]. Names and MatrixIR tensor IDs
are available as owned binding values. Input buffers are little-endian
F32 bytes in declaration order.

Batch size, input feature width, and hidden width may independently
range from one to four. All coefficients and states must have their
declared lengths and contain finite values within [−2, 2]. The encoder
validates all eleven arrays before copying bytes. The generated graph
contains 39 operations, at most 736 logical F32 words across its tensor
table and at most 384 scalar MatMul products.

## Calling the forward step

The encoder takes borrowed inputs and returns separate buffers. Select
an existing CPU or accelerator executor at the call site. The graph
produces only the next state after the selected runtime completes its
execution and cleanup. It does not encode a loss adjoint or perform an
optimization step. A host may use the returned state to start the next
step, or supply a different state at a sequence boundary. Hosts own
sequence handling, gradients accumulated across steps, and parameter
updates.
