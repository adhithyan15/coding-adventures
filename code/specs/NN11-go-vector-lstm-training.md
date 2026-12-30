# NN11 — Bounded Go vector LSTM training

The Go `neural-framework` package trains one scalar-feature sequence
at a time using the [NN11 LSTM gates](NN11-gated-recurrent-labs.md).
Each example starts from zero cell and hidden vectors. A terminal
hidden-state target supervises all timesteps through reverse-mode
differentiation.

## Shape and parameters

`NewLSTM(steps, LSTMParameters)` accepts 1–16 steps and 1–8 hidden
components. Width `H` is inferred from the input gate's scalar feature
weights and validated for all gates. Input/write, forget, candidate,
and read/output each have `H` feature weights, `H×H` source-major
recurrent weights, and `H` biases. Slot `source*H + destination`
connects the previous exposed hidden component to a destination.
Weights, biases, scalar samples and terminal targets must be finite
binary64 numbers in [−2, 2].

The affine projection sums recurrent products in ascending source order,
then combines the scalar input product, the recurrent sum, and the
bias. All four gates observe the same previous hidden vector.

```text
i[t] = sigmoid(affine(input,     x[t], h[t−1]))
f[t] = sigmoid(affine(forget,    x[t], h[t−1]))
g[t] = tanh(   affine(candidate, x[t], h[t−1]))
o[t] = sigmoid(affine(read,      x[t], h[t−1]))
c[t] = f[t] * c[t−1] + i[t] * g[t]
h[t] = o[t] * tanh(c[t])
```

Products on the last two lines are componentwise. The hidden readout
uses a squashed view of the unsquashed persistent cell. No gate
directly reads the cell. The parameters match the corresponding
[typed native F32 forward layout](NN-native-vector-lstm.md) after
rounding values to binary32.

## Loss and reverse pass

`Predict(sequence)` returns owned chronological `Cells` and `Hidden`
grids, each `T×H`. `Gradients(sequence, target)` returns the
pre-update terminal loss `½ sum((h[T−1] - target)²)` and all input,
recurrent and bias adjoints for all four gates. No averaging or
trainable initial vectors are used.

The reverse pass combines the incoming cell adjoint from the next
step with the derivative of the exposed hidden state through
`o[t] * tanh(c[t])`. For a component, if `dh` and `dc` are the
incoming adjoints, the total cell adjoint and predecessor routes are:

```text
dc_here = dc + dh * o[t] * (1 - tanh(c[t])²)
dc_prev = dc_here * f[t]
dh_prev = transpose(recurrent gates) applied to their preactivation adjoints
```

The input, forget, candidate and read preactivation adjoints use
`dc_here*g[t]`, `dc_here*c[t−1]`, `dc_here*i[t]` and
`dh*tanh(c[t])` before their activation derivatives. Parameter
contributions sum over time. In particular, later near-closed read
gates can leave a sizable raw cell while gradients still travel
through cell retention to earlier writes.

## Immutable learning and limits

`SGD(sequence, target, rate)` requires a finite positive rate and
returns a separately owned updated model and the pre-update adjoints.
Every staged coefficient must remain within [−2, 2]. An invalid
request or update returns the package's `ErrInvalid`, no next model,
and a zero result. Caller parameter slices, `Parameters()` results,
state readbacks and gradients are independent of model-owned arrays.
A nil or zero-value model rejects inference and gradient requests and
returns zero-value parameters. All shapes and value domains are
validated before evaluating a tape. Training has no wire checkpoint
or optimizer cursor.

The maximum tape holds 16 steps × 8 components × six vectors
(768 binary64 values). The params or their adjoints hold at most
320 binary64 values each. Three of the four activations use the
package's stable sigmoid. The forward and reverse sweeps each
project four bounded recurrent matrices per timestep.
