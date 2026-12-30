# NN13 Go masked softmax row

This [#20853](https://github.com/adhithyan15/coding-adventures/issues/20853)
CPU primitive implements one [NN13](NN13-attention-softmax-labs.md) attention
score row and its vector-Jacobian product in Go `neural-framework`.

## Forward

`MaskedSoftmaxRow(scores []float64, allowed []bool)` returns an opaque
`MaskedSoftmaxRowResult` and an error. `true` admits that column. The caller
supplies one mask entry per score. The function selects the maximum over only
admitted columns, visits them in column order to sum the shifted exponentials,
and divides them by their sum. A finite gap can be large enough that its
shift is negative infinity or its exponential underflows. Such a gap
contributes positive zero. An admitted maximum contributes `exp(0) = 1`.

```text
maximum = max(scores[i] for allowed i)
weights[i] = exp(scores[i] - maximum)  if allowed i, else +0
p[i] = weights[i] / sum(weights)
```

A fully masked row has an all-positive-zero probability vector. It is a valid
result and needs no maximum or denominator. `result.Probabilities()` returns a
fresh slice in column order. It returns nil on a zero-value result.

## Backward

`MaskedSoftmaxRowBackward(result MaskedSoftmaxRowResult, upstream []float64)`
applies the adjoint of the represented probabilities to an upstream row. A
masked column, a column whose probability rounded to zero, and every column
of a fully masked row receive positive zero. Only nonzero probabilities
participate in the weighted mean.

```text
mean = sum(p[i] * upstream[i] for p[i] > 0)
gradient[i] = p[i] * (upstream[i] - mean)  if p[i] > 0, else +0
```

The CPU uses the pairwise Jacobian identity factored into two exact dyadic
reductions, then rounds each output once to binary64.

```text
mass = sum(p[i] for p[i] > 0)
moment = sum(p[i] * upstream[i] for p[i] > 0)
gradient[i] = p[i] * (upstream[i] * mass - moment)
```

Use fixed 4,608-bit Go `math/big.Float` temporaries. Each represented
probability and finite derivative is a multiple of `2^-1074`. With at most
`2^16` columns and each probability at most one, the magnitude of a scaled
mass product or moment is below `2^1040`. The subtraction is below `2^1041`,
and the final product is a multiple of `2^-3222`. That range fits well within
the fixed precision. This retains small gradients through saturation and
cancellation across widely separated exponents. A constant derivative on
the participating columns yields an all-positive-zero gradient without
scratch arithmetic. Forward uses the platform's Go `math.Exp`.

## Limits, ownership, and failure

- Scores, mask, and upstream have matching row widths of 1–65,536. Validate
  shape and all provided floating-point entries, including masked columns,
  before allocating or returning an all-masked result. Scalars are finite.
- A zero-value forward result cannot drive backward. Admission failures or a
  non-finite final derivative return a zero result or nil gradient with
  `ErrMaskedSoftmaxRow`. A refused backward call leaves the result usable.
- The result retains only its owned probability row. Both caller inputs and
  exposed result slices are independent. Forward and backward run in `O(N)`
  time and allocate at most one row of 65,536 binary64 values per call.
  Backward reuses a fixed set of bounded-precision arithmetic temporaries.
  No capability or dependency outside the Go standard library is added.

Test mixed, singleton and fully masked rows, shape and finite refusal paths,
extreme finite logits and derivatives, input and output ownership, masked-column
independence, and a valid replay after failed calls. Compare bounded rows
with independent direct exponentials, pairwise adjoints, finite differences
and deterministic shift invariance. Fuzz shapes, mask values, numeric limits
and the backward contract. This is a row primitive. Causal-mask generation,
attention projections, and training larger attention graphs are separate.
