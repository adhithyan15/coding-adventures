# NN12 Go scaled attention logits

This [#20853](https://github.com/adhithyan15/coding-adventures/issues/20853)
primitive implements the scaled score stage of
[NN12](NN12-attention-qkv-labs.md) in Go `neural-framework`. One head consumes
projected query and key rows. The output can feed a separate masked softmax.

## Forward and backward

`ScaledDotProductLogits(query, key Grid) (Grid, error)` accepts rectangular
query `Q` of shape `Nq × D` and key `K` of shape `Nk × D`. It returns a
query-by-key score grid. Compute each dot product in increasing feature
order. Convert `D` exactly to binary64 and compute `math.Sqrt(float64(D))`.
Divide each sum by that binary64 denominator.

```text
logits[i,j] = sum(Q[i,f] * K[j,f] for f in 0..D-1) / sqrt(D)
```

`ScaledDotProductLogitsBackward(query, key, upstream Grid)` takes one upstream
derivative per score, with shape `Nq × Nk`. It returns a
`ScaledDotProductLogitGradients` value with owned `Query` and `Key` grids.
Visit query rows, then key rows, then features in increasing index order.
Each pair contributes to the same query and key rows across all scores.

```text
scaled = upstream[i,j] / sqrt(D)
dQuery[i,f] += scaled * K[j,f]
dKey[j,f]   += scaled * Q[i,f]
```

The two derivatives are separate even if the caller supplies the same
input grid for query and key. An upstream owner that used one shared input
can add the returned derivatives before propagating them further.

## Shape, resource, and error contract

- All dimensions are 1–256. The product `Nq × Nk × D` is at most 1,048,576.
  Check the work limit before allocation with integer division. Forward and
  backward both take `O(Nq*Nk*D)` time. Forward results contain at most 65,536
  binary64 values. Backward results contain at most 131,072 binary64 values
  across both grids, plus bounded row metadata.
- Validate rectangular shapes and every cell in the caller's provided grids.
  Inputs and upstream derivatives are finite. Start reductions at positive
  zero. Products and sums round separately to binary64 and must remain
  finite. A non-finite product or running sum causes an error immediately.
- `ErrScaledDotProductLogits` identifies admission and arithmetic failures.
  Failure returns a nil forward grid or an empty gradient pair. Input grids
  are borrowed read-only during each call. Returned grids own their rows.
  The caller retains the source rows and coordinates concurrent writes.
  The API has a pure, stateless boundary and uses existing package helpers.

Verify the NN12 three-token score fixture, rectangular one-hot examples,
all-coordinate Q/K finite differences against a direct scalar objective,
linearity in upstream derivatives, shape and work bounds, late arithmetic
faults, and output ownership. Include bounded fuzz inputs and a shared-input
case. Projection, normalization and value mixing are separate operations.
