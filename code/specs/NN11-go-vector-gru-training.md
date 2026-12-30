# NN11 — Bounded Go vector GRU training

The Go `neural-framework` package trains one fixed-length sequence at a time
using binary64 arithmetic and the [NN11](NN11-gated-recurrent-labs.md) reset
and update conventions. It reads one scalar feature per step, starts each
sequence with a zero hidden state, and returns every hidden state in
chronological order. The last state is the supervised prediction.

## Parameters and recurrence

`NewGRU(steps, GRUParameters)` accepts 1–16 steps and infers hidden width
`H` (1–8) from the reset input vector. The reset, update, and candidate gates
each own `H` scalar input weights, `H*H` recurrent weights, and `H` biases.
The recurrent grid is flattened source-major. The parameter from previous
state component `src` to destination `dst` is at `src*H + dst`.
All parameters, scalar inputs, and final-state targets are finite and lie
within the inclusive interval [−2, 2].

For one time step `t`, evaluate each affine destination in source order,
starting with the scalar input product plus bias. The input and bias terms
are separate for each gate.

```text
r = sigmoid(affine(reset,     x[t], h_previous))
z = sigmoid(affine(update,    x[t], h_previous))
g = r * h_previous
n = tanh(   affine(candidate, x[t], g))
h = (1 - z) * h_previous + z * n
```

Here the multiplications outside the affine maps are component-wise.
Reset is applied to the source components before the candidate's recurrent
matrix. The update value is the fraction of the candidate written, as in
NN11. A stable binary64 sigmoid exponentiates a nonpositive argument.
This model's bounds and layout permit exporting its rounded F32 values
to the native GRU forward graph independently of the trainer.

## Objective, updates, and ownership

`Predict(sequence)` returns an owned `T×H` grid.
`Gradients(sequence, target)` returns the half sum of squared final-state
errors and all three parameter adjoints in matching gate layout. One
reverse pass carries the hidden adjoint chronologically backward through
every timestep and sums the contributions to shared parameters without
averaging over timesteps or hidden components. There is no trainable
initial hidden state or separately supervised intermediate prediction.
Input and target lengths must equal `T` and `H` respectively.

`SGD(sequence, target, rate)` requires a finite positive rate and returns
a new immutable model and the pre-update gradient. Each candidate
parameter uses `parameter - rate * gradient`; a model is returned only
if all updated parameters are representable in the same [−2, 2] domain.
Constructor inputs, prediction results, parameters returned by
`Parameters()`, and gradients never alias model-owned data. Failed calls
return no model or partial result and leave the receiver unchanged.
A nil or zero-value receiver rejects inference, gradients and training.
`Parameters()` on such a receiver yields the zero parameter struct.
Errors use the package's `ErrInvalid`. SGD has no optimizer counter.
The [binary checkpoint](NN11-go-gru-checkpoint.md) specifies portable snapshots separately.

Fixed shape bounds limit one tape to 16 steps × 8 state components × 6
vectors (768 binary64 values), with 240 parameter values at maximum.
A forward pass evaluates three affine maps per step. The parameter and
state adjoints evaluate three transposed affine passes per step without
retaining a second tape. The shape/range checks happen before constructing
an owned model or evaluating a tape.
