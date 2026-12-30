# NN11 One-step GRU adjoints in MatrixIR

The Rust Neural Graph VM lowers one GRU step and its vector–Jacobian
product into a single F32 MatrixIR graph. The caller supplies both the
previous state and the upstream adjoint of the next state. Each batch
row represents an independent example. Parameter adjoints sum the
examples with no implicit averaging.

## Shapes and bindings

Batch, input width and hidden width are independently in 1–4. All
12 caller arrays are borrowed for encoding and must have their exact
declared length. Every value must be finite and in [−2, 2]. The encoder
checks all values and lengths before it creates the little-endian payloads.
Both boundaries are admitted and values outside the interval are refused.

The graph exposes owned, ordered binding arrays. The three leading
inputs are `samples` [B,I], `previous_state` [B,H] and
`upstream_hidden` [B,H]. The three leading outputs are `next_state`
[B,H], `input_adjoint` [B,I] and `previous_state_adjoint` [B,H].
They are followed by each gate's input weights [I,H], recurrent weights
[H,H] and bias [1,H] on the input side, and the corresponding shape
adjoints on the output side. Gate order is reset, update, candidate.
Weights are row-major, indexed by source then destination. Names such
as `reset_input_weights` and `reset_input_weight_adjoint` are discoverable
through the bindings.

## Forward and reverse equations

Let `x` be the input, `h` the previous state, and `g` the upstream
adjoint. The forward equations use the existing NN11 reset-before and
update-as-write conventions. Products between two state values below
are elementwise.

```text
r = sigmoid(x Wr + h Ur + br)
z = sigmoid(x Wz + h Uz + bz)
s = r * h
n = tanh(x Wn + s Un + bn)
next = (1 - z) * h + z * n

dn = g * z * (1 - n*n)
dz = g * (n - h) * z * (1 - z)
ds = dn Unᵀ
dr = ds * h * r * (1 - r)
dx = dn Wnᵀ + dr Wrᵀ + dz Wzᵀ
dh = g * (1 - z) + ds * r + dr Urᵀ + dz Uzᵀ
```

For each gate with delta `d` and recurrent source `p`, its weight and
bias adjoints are `xᵀ d`, `pᵀ d`, and the sum of `d` over the batch
axis. The candidate source is `s` and both other gates use `h`. The
adjoints differentiate the smooth equations with F32 intermediates.
No state or parameter is updated by the graph.

The graph uses the existing stable sigmoid expression from the native
NN11 forward lowerer. Legal affine logits have magnitude at most 34,
so its exponential arguments are nonpositive and its divisor is at least
one. The graph emits 82 operations and at most 1,404 logical F32 words
across all declarations, with at most 1,152 scalar MatMul products.
Independent CPU and Metal rounding can differ within F32 error.

## Execution

The encoder and graph construction do not select an executor or perform
device I/O. Run the graph through an existing selected execution boundary
and publish a result only after that boundary returns success. Its ordinary
admission, completion and cleanup failures still apply. All coefficients,
states, upstream and results remain explicit graph inputs or outputs.
