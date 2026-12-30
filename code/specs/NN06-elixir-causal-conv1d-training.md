# NN06 — Elixir two-tap causal Conv1D training

The Elixir `neural_network` package trains a single-channel causal
convolution with two shared weights, one shared bias and a Tanh
activation. It applies the shared-kernel gradient principle in
[NN06](NN06-convolution-training-labs.md) to chronological, zero-padded
sequences. Dilation measures the distance in timesteps between the
delayed tap and the current tap.

## Parameters and arithmetic

`NeuralNetwork.CausalConv1D.Parameters` holds `delayed_weight`,
`current_weight`, `bias` and integer `dilation`. Coefficient order is
oldest to current for the taps. For chronological sample `x[t]`, define
`history[t] = x[t-dilation]` when `t >= dilation` and zero otherwise.

```text
z[t]         = (bias + history[t] * delayed_weight) + x[t] * current_weight
y[t]         = tanh(z[t])
residual[t]  = y[t] - target[t]
local[t]     = residual[t] * (1 - y[t] * y[t])
loss         = mean(0.5 * residual[t] * residual[t])
delayed_grad = mean(local[t] * history[t])
current_grad = mean(local[t] * x[t])
bias_grad    = mean(local[t])
```

The objective and adjoints reduce in chronological order using F64.
`predict(parameters, signal)` returns one output per sample.
`gradients(parameters, signal, target)` returns a `Gradient` struct
with fields `loss`, `delayed_weight`, `current_weight` and `bias`.
The latter three name parameter adjoints.

Dilation is in [1, 8]. Signal and target are bounded proper lists of
1 through 128 numbers in [−2, 2]. Both lists must have the same length.
Coefficients are finite numbers in [−4, 4]. The admitted values bound
the affine preactivation by 20, the loss by 4.5, and each adjoint by 6.

## Checked update and dependency seam

`step(parameters, signal, target, rate)` uses the built-in CPU
adjoints. `step(parameters, signal, target, rate, provider)` accepts
a module implementing
`NeuralNetwork.CausalConv1D.GradientProvider.gradient/3`.
The callback receives the same validated parameters, signal and target,
exactly once after validation. Its result is `{:ok, %Gradient{}}`
or `{:error, reason}`. The update accepts loss in [0, 5] and each
gradient in [−8, 8] to cover the built-in numerical bounds.

The rate is finite in (0, 1]. A successful step returns
`{:ok, next_parameters, gradient}` with the pre-update gradient and
loss. The next coefficients are the original coefficients minus rate
times gradient. The entire candidate must satisfy the coefficient range
before it is published. Dilation is a fixed model parameter.

Invalid inputs yield `{:error, :invalid_parameters}`,
`{:error, :invalid_signal}`, `{:error, :invalid_target}`, or
`{:error, :invalid_learning_rate}`. An unsuitable module yields
`{:error, :invalid_gradient_provider}`. Callback refusal forwards
`{:error, {:gradient_refused, reason}}`. Raised exceptions, throws
and caught exits yield `{:error, {:gradient_failed, kind}}`, with
kind `:error`, `:throw`, or `:exit`. A malformed or out-of-range
reply yields `{:error, :invalid_gradient_reply}`. A complete step
with an out-of-range candidate yields
`{:error, :update_out_of_range}`.

Each failure returns only an error. The caller retains the original
immutable model and can retry after correcting the input, gradient
provider or rate. The transaction concerns returned model values.
An injected module owns any side effects it performs.

## Verification

Check asymmetric delay and current taps, left-padding edges and
prefix invariance. Compare every derivative with an independent
central difference on bounded generated signals. Fit a seeded
history-dependent target and check a disjoint held-out sequence
against both its starting loss and a current-only ablation. Exercise
typed failure paths with an injected provider, including zero callback
calls on rejected input and a rejected final coefficient followed by
a successful retry from the original model.
