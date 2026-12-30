# NN06 Go global max pooling

This [#20853](https://github.com/adhithyan15/coding-adventures/issues/20853)
CPU primitive reduces one one-dimensional feature map to a scalar and routes
one upstream derivative to the selected position. A CNN motif detector can
compose [NN06](NN06-convolution-training-labs.md) valid correlation, an
activation and this pooling operation.

## Forward and backward

`GlobalMaxPool1D(input []float64) (GlobalMaxPool1DResult, error)` visits the
feature map from left to right. Each strictly greater value replaces the
current winner. Equal values keep the lowest zero-based index, even when
their only difference is the sign of zero. The result's `Value()` returns
the exact binary64 value at that index, and `Index()` returns the index.

`GlobalMaxPool1DBackward(result GlobalMaxPool1DResult, upstream float64)
([]float64, error)` returns a fresh gradient with the input's original length.
The selected position receives `upstream` unchanged. All other positions
receive positive zero. For a tie this is the subgradient that treats the
first maximum as the sole winner.

```text
winner = lowest i such that input[i] equals max(input)
value = input[winner]
gradient = [0, ... , 0]
gradient[winner] = upstream
```

## Boundaries

- Accept 1–65,536 binary64 values. All input values must be finite, including
  values after the winning position. Check the length before inspecting values.
- Forward is `O(N)` time and constant additional space. The result holds only
  the selected value, index and original length. It retains no input slice.
- Backward accepts only a forward result and a finite upstream derivative.
  A zero-value result is invalid. Backward allocates at most 65,536 binary64
  values and never refers to the original input. Every returned slice is
  caller-owned. Copies of the result can each route their own derivative.
- `ErrGlobalMaxPool1D` identifies admission failures with `errors.Is`. A
  failure returns the zero result or a nil gradient. Neither call writes to
  the input slice or requires a host capability.

Test exact indices and value bits, including signed zero, equal maxima,
negative inputs and repeated winners. Compare with an independent scalar
reference, check the routing property for a bounded seeded set, and compare
finite differences on non-tied inputs. Fuzz sizes, value encodings, ties,
and non-finite inputs and upstream derivatives. Ties are tested against the
declared subgradient directly.
