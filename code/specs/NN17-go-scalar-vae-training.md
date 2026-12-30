# NN17 — Go scalar variational autoencoder training

The Go `neural-framework` package runs the
[NN17 scalar variational autoencoder](NN17-variational-autoencoder-labs.md)
on the CPU. One F64 sample passes through separate affine mean and
log-variance encoders into a one-dimensional Gaussian latent value.
The caller supplies the saved noise for every example. An affine
decoder reconstructs the sample. The model needs neither a random
provider nor a device at evaluation or training time.

## API

`ScalarVAEParameters` is a six-number value. Its fields are
`MeanWeight`, `MeanBias`, `LogVarianceWeight`, `LogVarianceBias`,
`DecoderWeight`, and `DecoderBias`. A `ScalarVAEExample` holds
`Input` and `Epsilon`.

- `parameters.Evaluate(example, beta)` exposes the mean, log-variance,
  variance, standard deviation, the contribution from the saved noise,
  latent value, reconstruction, residual, reconstruction loss, KL, and
  total loss.
- `parameters.Gradients(batch, beta)` returns mean total loss, mean
  reconstruction loss, mean KL, and a gradient in the parameter order
  above. Each example supplies both its input and saved noise.
- `parameters.SGD(batch, beta, rate)` evaluates that same batch and
  returns a new parameter value and the pre-update batch result.
  Callers publish the returned parameters only after success.

Inputs and outputs are ordinary Go values. Batch slices are read for
the duration of a call. Model parameters and results own no shared
storage. Concurrent callers can reuse parameter values and keep their
batch slices immutable while making calls.

```go
parameters := neuralframework.ScalarVAEParameters{
    MeanWeight: 0.4, DecoderWeight: 1,
}
examples := []neuralframework.ScalarVAEExample{
    {Input: 1, Epsilon: 0.5},
}
next, snapshot, err := parameters.SGD(examples, 0.1, 0.1)
```

## Arithmetic and admission

Use NN17's half squared reconstruction error and beta-weighted KL
divergence. Use `Exp(0.5 * logVariance)` for the sampled standard
deviation and `Expm1(logVariance)` for the log-variance KL derivative.
For the KL objective, evaluate `exp(v)-1-v` without subtracting one
from an already rounded exponential. For `abs(v) <= 0.001`, the
series through the sixth power preserves the quadratic term near zero.
Reduction follows the caller's batch order. Gradients and both
objective parts are averaged by the number of examples.

A batch contains 1 through 256 examples. Input and epsilon values
are finite with magnitudes at most two. Parameters are finite with
magnitudes at most four. Beta is finite in [0, 1], and the SGD rate
is finite in (0, 1]. The maximum log-variance magnitude is twelve
and the reconstruction error magnitude is less than 3,300. These
limits bound the forward, backward, and batch arithmetic.

Malformed inputs return a `ScalarVAEError` with an error kind.
An invalid example also reports its position, indexed from zero.
A non-example error has index −1. A failed evaluation or gradient
returns a zero result. SGD checks the complete candidate against
the parameter domain. A failed update returns the original
parameters and a zero batch result. The caller can retry the same
parameters with corrected data or a smaller rate.

## Conformance

Use the existing saved-noise NN17 example for forward, analytic
adjoints, and one exact-fixture SGD step within the published
tolerance. Audit all six adjoints using centered differences with
fixed epsilon, including beta zero and nonzero. Generated rows cover
asymmetric parameters, signed samples and noise, and batched
reduction. A seeded synthetic fit uses disjoint held-out inputs and
exercises both objective terms. Error cases include a failure caused
by the final coefficient update and a valid retry.

Training checkpoints, exported graph shape and dtype, model
metadata, and executor selection belong to their respective
interfaces. A consumer needs the frozen parameters and independent
sample and epsilon inputs to reproduce a prediction.
