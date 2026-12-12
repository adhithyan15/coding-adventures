# NN60: Torch Normalization Autograd

Status: draft Python `ml-framework-torch` reference contract.

## Scope

This contract adds reverse-mode gradients to the existing Python
`BatchNorm1d` and `LayerNorm` implementations in
`code/packages/python/ml-framework-torch`. It preserves their current rank-two
inputs, forward formulas, population variance, BatchNorm running-statistic
update rule, train/eval behavior, registered `weight` and `bias` parameters,
shape, and device label.

The operation must participate in the existing `ml-framework-core` autograd
graph through `Function.apply`. With gradient tracking enabled, gradients flow
to each differentiable input among `x`, `weight`, and `bias`; the operation
does not modify any of those tensors in-place. Existing `Parameter` objects
remain registered on the layer. Inputs that do not require gradients receive
no gradient contribution. `no_grad()` suppresses graph construction while
preserving the normal forward result and BatchNorm's training-mode statistics
update, as specified by NN53.

This contract is limited to two-dimensional `(batch, features)` tensors and
the existing `BatchNorm1d` and `LayerNorm` APIs. It does not add other
normalization layers, arbitrary normalized axes, a shared normalization
platform, a VM adapter, cross-framework behavior, mixed precision, or complex
values. Parameter-only `Module.state_dict()` is not a full BatchNorm resume
checkpoint: the non-parameter `running_mean` and `running_var` buffers are not
serialized by that API, and NN60 does not change that behavior.

## Accepted shapes and constructor values

`BatchNorm1d(num_features, eps=1e-5, momentum=0.1)` requires
`num_features` to be a positive Python integer; `bool` is not accepted as an
integer. `LayerNorm(normalized_shape, eps=1e-5)` applies the same rule to
`normalized_shape`. Both parameters have shape `(features,)`.

Both layers accept only rank-two input. The feature dimension must equal the
constructor dimension and must be positive. The batch dimension must also be
positive; a zero-row batch is rejected in training and evaluation. These
explicit rules avoid division by an empty reduction dimension and apply
consistently even when evaluation would otherwise return an empty tensor.
Shape and constructor errors raise `ValueError` before any running-statistic
mutation.

`eps` is a finite, non-boolean real value strictly greater than zero for both
layers. BatchNorm `momentum` is a finite, non-boolean real value in `[0, 1]`.
Invalid values raise `ValueError` during construction. `momentum=0` leaves
running statistics unchanged; `momentum=1` replaces them with the current
batch statistics. No clamping, silent defaulting, or coercion of booleans is
performed.

## Forward behavior preserved

For BatchNorm training, each feature `j` uses the batch mean
`mu[j] = sum_i(x[i,j]) / N` and population variance
`var[j] = sum_i((x[i,j] - mu[j])^2) / N`, where `N` is the batch size.
Normalization is `z[i,j] = (x[i,j] - mu[j]) / sqrt(var[j] + eps)` and
`y[i,j] = weight[j] * z[i,j] + bias[j]`.

Training updates the buffers exactly once per forward call, using the existing
convention `running = (1 - momentum) * running + momentum * batch_statistic`.
Both the batch variance used for normalization and the value incorporated into
`running_var` are population variances; do not switch to an unbiased estimate.
The output is computed from the batch statistics for that call. The running
buffers are state, not differentiable inputs: no gradient is returned for them
and backward must not change them.

For BatchNorm evaluation, use the current `running_mean` and `running_var` as
fixed statistics in the same normalization and affine formula. Evaluation
does not update those buffers. For LayerNorm, compute the mean and population
variance independently across the feature dimension for each row, then apply
the same normalization and affine formula. LayerNorm has no running
statistics and has identical forward behavior in training and evaluation.

The returned tensor has the input shape and device label. Its values match the
existing formulas within the package's established floating-point tolerance;
the implementation must not change initialization (`weight=1`, `bias=0`) or
the observable train/eval state behavior while attaching autograd history.

## Reverse-mode contract

Let `g[i,j] = dL/dy[i,j]` be the upstream gradient and let
`z[i,j]` denote the normalized value before the affine parameters. Since each
affine parameter coordinate `j` is shared across batch rows, its gradient
sums all rows for both layers:

```text
dL/dbias[j]   = sum_i(g[i,j])
dL/dweight[j] = sum_i(g[i,j] * z[i,j])
```

For the input gradient, BatchNorm training reduces over batch rows separately
for each feature. LayerNorm reduces over features separately within each row.
Let `K` be the number of elements in the input's normalization group (`N` for
BatchNorm and `features` for each LayerNorm row), and let
`mean_g = sum(g) / K` and `mean_gz = sum(g * z) / K` within that group. Then:

```text
dL/dx = weight * inv_std * (g - mean_g - z * mean_gz)
inv_std = 1 / sqrt(population_variance + eps)
```

For BatchNorm evaluation, running statistics are constants rather than
functions of the current input. The input gradient is therefore
`g * weight * inv_std`, while weight and bias gradients remain the reductions
above using the evaluation-normalized `z`. Neither evaluation nor backward
updates the running buffers.

All gradients have the corresponding input/parameter shape and device. The
custom autograd operation receives `x`, `weight`, and `bias` in that order;
BatchNorm evaluation's running buffers are constant context, and if they are
passed as Tensor arguments their backward slots return `None`. Scalar options
and the train/eval choice are not differentiable. Gradients are accumulated by
the existing autograd engine and do not overwrite an existing `.grad`. The
`Function.apply` boundary must honor NN53 tracking state, including nested
`no_grad()` and exception restoration. Running-stat buffers are never
gradient-producing arguments.

## Independent oracles and regression requirements

Before repair, regression tests must demonstrate that backward through both
layers currently fails to reach the input and affine parameters. The tests
must use the public layer call and `Tensor.backward()` path, not invoke a
private derivative helper alone.

For both layers, verify every coordinate of input, weight, and bias gradients
against an independently computed analytic oracle and central finite
differences of a weighted scalar loss. Use nonuniform upstream weights so the
input-gradient checks do not collapse to the zero-gradient result produced by
a uniform sum of normalized values. Include multiple batch rows and features,
non-unit/nonzero affine parameters, and nonzero upstream gradients.

BatchNorm coverage must distinguish training from evaluation: verify the
training input gradient includes the mean/variance reduction terms; verify
evaluation uses fixed running buffers and the direct input derivative; check
that one training forward updates each running buffer exactly once using the
population-variance formula; and check evaluation/backward do not update them.
Also verify buffers are not registered as parameters or connected to the
autograd graph. LayerNorm coverage must show reductions are independent per
row, and that train/eval produce the same values and gradients.

Retain and extend the existing shape/forward tests for accepted rank and
feature shapes, positive constructor dimensions, zero batch/features,
invalid `eps`, and invalid BatchNorm `momentum`; verify rejected inputs do not
mutate running state. Check output shape/device and parameter registration.
Exercise tracked and `no_grad()` calls, including a training-mode BatchNorm
call inside `no_grad()` that still updates running statistics without creating
an autograd edge. Negative controls should include a detached-output mutant,
a BatchNorm backward mutant that omits the batch reduction terms, an
evaluation mutant that differentiates through running statistics, and a
LayerNorm mutant that reduces across batch rows instead of within each row.

## Evidence boundaries

The package-local Warrant model may encode a separately reviewable bounded
gradient/reduction relation and useful faulty controls. It is not an execution
of the Python layer, a binding to the source, or evidence that binary64
floating-point behavior matches a mathematical model. Report Python tests,
finite-difference checks, package coverage, Warrant evaluation, and any
source-equivalence or type-checking lane separately. Do not claim source proof,
type checking, SAT discharge, broad CWE coverage, or a general normalization
platform from this contract alone.
