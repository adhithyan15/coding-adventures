# NN15 Go position-wise feed-forward rows

This [#20853](https://github.com/adhithyan15/coding-adventures/issues/20853)
CPU primitive supplies one position's feed-forward portion of an
[NN15 decoder](NN15-tiny-decoder-training-labs.md). The same block can serve
each token position with shared parameters. Each position's forward result
and derivatives depend only on that position's input and upstream row.

## Public surface

`NewFeedForwardRow(first, second Layer) (*FeedForwardRow, error)` takes the
existing Go dense `Layer` type. The first activation must be `ReLU`, and the
second must be `Linear`. Kernel shapes are input-by-hidden and
hidden-by-output, with one bias per column. The constructor validates the
limits and takes owned copies of both layers.

`(*FeedForwardRow).Forward(input []float64)` returns a `FeedForwardRowResult`
that retains owned input, hidden, and output rows. `result.Output()` gives a
fresh copy of the output. A zero-value result has a nil output.

`(*FeedForwardRow).Backward(result FeedForwardRowResult, upstream []float64)`
returns `FeedForwardRowGradients` with `Input`, `WeightGradients [2]Grid`,
and `BiasGradients [2][]float64`. The arrays use forward layer order. A result
must come from the same immutable parameter allocation. A block value copy
shares that allocation. Constructing another block or assigning it to the
original variable does not transfer the earlier result. A caller can sum
independently returned parameter gradients across positions before applying
its optimizer.

## Arithmetic

```text
preactivation[j] = sum(input[i] * first.weights[i,j]) + first.biases[j]
hidden[j] = max(+0, preactivation[j])
output[k] = sum(hidden[j] * second.weights[j,k]) + second.biases[k]
```

Each sum traverses its input coordinates in increasing order from positive
zero. Products, sums, and the bias addition round separately to binary64.
Both signs of zero choose the zero ReLU derivative. At a nonpositive hidden
coordinate, both kernel columns/rows incident to that ReLU and its first
bias derivative receive positive zero. The inactive route requires no
upstream product. Each active hidden-coordinate derivative is the dot
product of the output gradient and the corresponding second-kernel row.
Use the input and hidden rows in the two outer products for parameter
gradients. The input adjoint contracts the hidden derivative with the first
kernel in increasing hidden order, and the second bias gets its upstream
coordinate unchanged.

## Bounds and failure

- Input, hidden, and output widths are each 1–256. The combined kernel cell
  count `I*H + H*O` is at most 65,536. Check this bound before owned layer or
  output allocation. Each call takes work linear in the combined kernel
  cell count. The block owns its two kernels and biases. A forward result
  owns three feature rows and references its immutable parameters.
- Reject ragged/mismatched shapes, nonfinite parameters, input or upstream
  cells, and any nonfinite rounded product or sum. Validate every supplied
  cell even when a corresponding activation is inactive. An invalid call
  returns a nil block or an empty result with `ErrFeedForwardRow`.
- Nil and zero-value blocks, zero-value forward results, and foreign
  forward results are rejected. Callers can reuse a valid forward result
  after an invalid backward call. Block parameters and saved rows are
  read-only after construction. Callers own returned copies and gradients.

Verify positive, negative, and signed-zero activation branches, exact
separate rounding, position and snapshot independence, deterministic limits,
late arithmetic refusals and recovery, and every input and parameter
coordinate against an independent finite-difference objective. Include
native fuzz and deliberate faults in inactive gates and shared derivatives.
