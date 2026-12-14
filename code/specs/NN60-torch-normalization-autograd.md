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

`eps` is a non-boolean `numbers.Real` that converts to a finite binary64
`float` strictly greater than zero. Store that normalized float. Reject conversion
overflow, non-finite conversion results and positive values that underflow to
zero with a bounded `ValueError` during construction. Representable `Fraction`
values remain supported; positivity before rounding alone is insufficient.

BatchNorm `momentum` must first be a non-boolean `numbers.Real` whose original
value lies in `[0, 1]`, before any binary64 rounding. Thus a rational slightly
above one or a tiny negative rational is rejected even if conversion rounds
into the interval. Then convert and store a finite binary64 float; an in-range
positive momentum may round to zero because zero is a valid boundary. Unsupported
conversions raise `ValueError`. Never interpolate an invalid numeric value into
these bounded diagnostics. Invalid values raise `ValueError` during construction. `momentum=0` leaves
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

For BatchNorm training, the affine weight is constant within each feature's
batch reduction. For each feature `j`, let `mean_g[j]` and `mean_gz[j]` be the
means across batch rows of `g[i,j]` and `g[i,j] * z[i,j]`. Then:

```text
dL/dx[i,j] = weight[j] * inv_std[j] *
              (g[i,j] - mean_g[j] - z[i,j] * mean_gz[j])
inv_std[j] = 1 / sqrt(population_variance[j] + eps)
```

For LayerNorm, the affine weight varies along the same feature axis used for
the input reduction and must be applied to the upstream gradient before taking
either mean. For row `i`, define `q[i,j] = weight[j] * g[i,j]`; let
`mean_q[i]` and `mean_qz[i]` be means across features in that row of `q[i,j]`
and `q[i,j] * z[i,j]`. Then:

```text
dL/dx[i,j] = inv_std[i] *
              (q[i,j] - mean_q[i] - z[i,j] * mean_qz[i])
inv_std[i] = 1 / sqrt(row_population_variance[i] + eps)
```

Do not pull `weight[j]` outside those LayerNorm means. `weight` is a vector
and is not constant within a row's feature reduction.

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
differences of the weighted scalar loss `sum(y * upstream)`. Use nonuniform
upstream gradients and unequal affine weights so input-gradient checks cannot
collapse to a uniform-sum zero or hide a weight incorrectly moved outside an
axis reduction. Include multiple batch rows and features, non-unit/nonzero
affine parameters, and nonzero upstream gradients.

The independent LayerNorm oracle must include this exact rational fixture:

```text
x        = [[0, -4], [2, 0]]
weight   = [2, -1]
bias     = [1/2, -1/4]
eps      = 105/16
upstream = [[1, 2], [-1, 3]]
z        = [[8/13, -8/13], [4/11, -4/11]]
dx       = [[840/2197, -840/2197], [210/1331, -210/1331]]
dweight  = [36/143, -332/143]
dbias    = [0, 5]
```

For the first input coordinate, the correct derivative is `840/2197` (about
`0.3823395539`); the incorrect weight-outside-means formula gives `-420/2197`
(about `-0.19116977696`). Compare central differences with step `1e-5`
coordinate by coordinate; the independent oracle's maximum absolute error
must be at most `2e-8`. State the separate tolerance used for production
binary64 comparisons. Never use only uniform affine weights in the LayerNorm
oracle. Also assert that every LayerNorm input-gradient row sums to zero within
the stated floating-point tolerance; the normalized output is invariant to a
constant shift of every feature in that row.

BatchNorm coverage must distinguish training from evaluation: verify the
training input gradient includes the mean/variance reduction terms; verify
evaluation uses fixed running buffers and the direct input derivative; check
that one training forward updates each running buffer exactly once using the
population-variance formula; and check evaluation/backward do not update them.
Also verify buffers are not registered as parameters or connected to the
autograd graph. LayerNorm coverage must show reductions are independent per
row, and that train/eval produce the same values and gradients.

For BatchNorm training finite differences, reset running mean and variance to
the same initial values before every positive and negative perturbation, or
compute the scalar loss through a pure function of current-batch statistics.
This prevents running-state mutation across probes from changing the
objective being differentiated.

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

## Model runner admission and merged embedding boundary

The normalization runner evaluates only its own model. The merged embedding
model uses external lookup/scatter hosts and remains validated separately by
`code/scripts/validate_torch_embedding_warrant.mjs`; preserve its seven checks,
two seeded claims and both independent faulty-host controls. Calling that model
with an empty host map is an integration failure, not a rejected mutant.

Normalization admission pins the ten named examples and two named claims in
`ml_framework_torch_normalization.warrant`, including their kinds. Missing,
extra, duplicate, renamed, converted or malformed checks fail closed. The
runner owns fixed seed 20261213 and 128 samples per claim; a compiler collaborator
receives those exact options and cannot select a smaller caller-supplied budget.
Model results do not attest that an untrusted compiler honored its budget.

Both deliberate model edits require exactly one mutation anchor, the original
suite identities/kinds, and failure of the named independent arithmetic example.
A parser/import/setup error, absent anchor, unapplied edit, unexpected panic or
only an unrelated failing check is not evidence that the intended defect was
detected. Pure admission/evaluation helpers receive model text and the compiler
operations explicitly; filesystem, arguments, imports and output stay in the
CLI adapter. No CI gate is added here; adoption remains tracked by #21302.

Regressions must execute the actual runner/evaluator, including removal, rename,
duplicate and claim-to-example downgrade, malformed result and escaped mutant
cases. Retain the failing integration and admission regressions before repair.
