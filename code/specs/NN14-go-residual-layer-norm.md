# Go CPU residual LayerNorm row

For one token of width 1–256, take equal-width binary64 residual, branch,
scale (gamma) and offset (beta) rows and a positive finite epsilon. The
population statistics cover the feature coordinates of this token. Each
intermediate uses separately rounded binary64 arithmetic.

Compute the residual sum elementwise. Use its first element as an anchor,
then center each difference about the mean difference. This keeps a large
common offset from entering the mean and variance simultaneously. Sum the
squared centered differences divided by width. Set the denominator to
`sqrt(variance + epsilon)`, then divide the centered values by the
denominator and apply gamma and beta. Inputs and every material
intermediate must be finite. An error publishes no result.

The forward result owns its output, normalized values and gamma snapshot.
It returns callers a fresh output copy. Backward accepts one finite upstream
gradient of the same width. The zero value of the result cannot run
backward. Let `z` be the saved normalized values, `q = upstream * gamma`,
`m = mean(q)`, and `dot = mean(q * z)`. Both input adjoints are
`(q - m - z * dot) / denominator`. The gamma adjoint is `upstream * z`,
and the beta adjoint copies upstream. All four arrays are independently
owned. At width one the normalized value and input and gamma adjoints are
positive zero, with output beta and beta adjoint upstream.

Qualification uses the existing NN14 add-and-normalize fixture, direct
finite differences in both inputs and both affine parameters, generated
ownership and rejection properties, and bounded native fuzzing.
