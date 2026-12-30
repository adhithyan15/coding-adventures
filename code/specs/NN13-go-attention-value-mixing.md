# NN13 Go attention value mixing

This [#20853](https://github.com/adhithyan15/coding-adventures/issues/20853)
primitive implements the value-mixing stage of
[NN13](NN13-attention-softmax-labs.md) in Go `neural-framework`. It accepts
caller-supplied finite weights, including signed and unnormalized rows.
Attention callers can supply their softmax probabilities.

## Forward and backward

`MixAttentionValues(weights, values Grid) (Grid, error)` takes weights `P`
with shape `Tq × Tk` and values `V` with shape `Tk × Dv`. It returns the
context grid with shape `Tq × Dv`. Each context coordinate is accumulated in
increasing key order.

```text
context[i,f] = sum(P[i,j] * V[j,f] for j in 0..Tk-1)
```

`MixAttentionValuesBackward(weights, values, upstream Grid)` accepts the
context derivative `U` with shape `Tq × Dv`. Its `AttentionValueGradients`
result holds `Weights` and `Values`, with dimensions matching `P` and `V`.
Visit query rows, key rows and features in increasing index order.

```text
dWeights[i,j] += U[i,f] * V[j,f]
dValues[j,f]  += P[i,j] * U[i,f]
```

## Zero weight rows and masks

A zero weight row yields a positive-zero context row and contributes
positive zero to the value derivative. Its weight derivative is still the
contraction of that row's upstream derivative and `V`, and can be nonzero.
When the weight row comes from a fully masked softmax, pass its weight
derivative to that softmax's backward operation to get the zero score
derivative. Both stages apply their own shape and arithmetic checks.

## Limits, ownership, and errors

- Each dimension is 1–256, and `Tq × Tk × Dv` is at most 1,048,576. Check
  the product by integer division before allocating. Forward and backward
  both take `O(Tq*Tk*Dv)` time. Results hold at most 65,536 binary64 values
  for forward or 131,072 for backward, plus bounded row metadata.
- Validate rectangular inputs, shape compatibility, and every supplied
  value. Products and sums round separately to binary64 and must remain
  finite. Each accumulator starts at positive zero.
- `ErrMixAttentionValues` identifies invalid shapes or arithmetic. Failure
  returns a nil context or an empty gradient pair. Callers can reuse the
  input grids after failure. Each gradient grid owns its rows, even when
  both inputs share backing storage. The caller coordinates concurrent
  writes to any borrowed data. The two functions use only pure operations.

Verify the checked-in causal and unmasked NN13 value-mixing traces, a
rectangular and an aliased-input case, zero weight rows, backward support,
all-coordinate finite differences against an independent contraction,
upstream linearity, separately rounded arithmetic, work and shape bounds,
and late failures with a valid retry. Exercise bounded fuzz and an isolated
composition with the score and masked-softmax primitives.
