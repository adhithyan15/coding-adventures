# Native F32 MatrixIR Elman adjoints

The Rust neural graph VM lowers a bounded tanh vector Elman recurrence and
its reverse pass to native F32 [MatrixIR](MX01-matrix-ir.md) for
[#20853](https://github.com/adhithyan15/coding-adventures/issues/20853).
A dynamic final-state cotangent can come from a loss or another layer.
The caller selects the executor and applies any optimizer update.

## API and layout

`elman_adjoints::build_elman_adjoints_graph(shape, parameters)` takes an
`ElmanAdjointShape { batch, steps, width }` with B in 1–4, T in 1–8,
and H in 1–4. `ElmanAdjointParameters` contains borrowed F32 slices
`input_weights [H]`, `recurrent_weights [H,H]`, and `biases [H]`.
The recurrence uses row-major source-by-destination weights. The
validated graph owns its packed constants.

Call `encode_elman_adjoint_inputs(shape, initial, sequence, cotangent)`
with row-major `initial [B,H]`, scalar samples `sequence [B,T]`,
and `cotangent [B,H]`. The ordered little-endian F32 graph inputs are
initial state, T sample columns of shape `[B,1]` in time order, then
the final-state cotangent. Validate all dimensions and exact slice
lengths, then reject any nonfinite or out-of-range coefficient or
operand before encoding. All admitted values are in [−32,32].
When submitting bytes directly, the caller enforces the same contract.

The graph returns the final state `[B,H]`, T input-adjoint columns
`[B,1]` in time order, the initial-state adjoint `[B,H]`, the input
weight adjoint `[1,H]`, the recurrent weight adjoint `[H,H]`, and
the bias adjoint `[H]`. The result also exposes named tensor IDs.
Batch members have independent state and share the same parameters.

## Forward and reverse

Let `x_t` be one sample column, `W` the input row, `R` the recurrent
matrix, and `b` the bias row. Broadcast the bias over the batch.

```text
h_t = tanh((x_t W + h_{t-1} R) + b)
delta_t = carry_t * (1 - h_t * h_t)
dX_t = delta_t W^T
carry_{t-1} = delta_t R^T
dW_t = x_t^T delta_t
dR_t = h_{t-1}^T delta_t
db_t = reduce_sum(delta_t, axis 0)
```

The first preceding state is the supplied initial row for each sequence.
Seed the reverse pass with the supplied final-state cotangent and visit
time in reverse order. Return the final reverse carry as the initial
state adjoint. Reduce over the batch in each MatMul or single-axis
`ReduceSum`; add the shared parameter contributions in reverse time.
A zero final cotangent gives zero derivatives. With zero recurrent
weights, only the last sample can have a nonzero adjoint, while the
shared recurrent adjoint still uses the preceding state of that step.
No state or gradient is reused between separate executions.

## Bounded native execution

The graph uses F32 `Const`, `Broadcast`, `MatMul`, `Add`,
`Tanh`, `Mul`, `Sub`, `Transpose`, and single-axis `ReduceSum`.
There are `4 + 18*T` operations and `3*B*T*H*(1+H)` dense
multiply-add terms. The maximum geometry has 148 operations, 1,920
terms, and 1,904 F32 words in the tensor table. The constant literals
add 60 F32 words, for an inclusive total of 7,856 logical bytes.
Every tensor is at most 16 F32 words, with rank at most two.

A finite tanh output has magnitude at most one. Each reverse carry can
grow by at most 128 per time step under the input width and weight
limits. Even full-length carries and accumulated parameter derivatives
remain within binary32 range. Native backend results can differ in
rounding and are compared within a stated tolerance.

Qualification covers nonzero initial states, arbitrary and zero
cotangents, one step, zero recurrent weights, all output bindings,
malformed dimensions and input data, independent finite differences,
and real CPU and Metal replay against native language reference
implementations.
