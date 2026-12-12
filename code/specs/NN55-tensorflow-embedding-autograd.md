# NN55: TensorFlow Embedding Lookup and Gradient Semantics

Status: contract for `ml-framework-tf.keras.layers.Embedding`.

## Scope

NN55 specifies the existing one-dimensional lookup API in the Python
TensorFlow-style package `ml-framework-tf`. It does not change the separate
`ml-framework-keras` layer or add a generic gather operation to
`ml-framework-core`. Embedding indices are discrete values and have no gradient
with respect to them.

## Constructor and input contract

`input_dim` and `output_dim` are positive exact Python integers; booleans are
rejected. The index tensor must have rank one, preserving the current
`Embedding` API. Its values may be exact Python integers already present in
`Tensor.data`, or finite floats whose value is integral. Fractional and
non-finite values raise `ValueError`. Finite integral values outside
`[0, input_dim)` raise `IndexError`; this includes arbitrarily large Python
integers without first converting them to float. The shape check occurs before
lookup. An empty rank-one index tensor is valid and produces shape
`(0, output_dim)`.

No arbitrary batch, vocabulary, or output-size cap is introduced. Lookup uses
storage proportional to the selected rows; the gradient is a dense tensor with
the embedding-table shape, as required by the current core autograd API. This
specification makes no stronger allocation, timing, or denial-of-service claim.

## Forward and backward

For a table `W` with shape `(input_dim, output_dim)` and indices `I` with shape
`(batch,)`, the result has shape `(batch, output_dim)` and row `k` equals
`W[I[k], :]`. The returned tensor owns fresh output storage. The lookup saves a
snapshot of validated indices and shape metadata for backward, so later
mutation of the caller's index data cannot redirect gradient accumulation.

For upstream gradient `G`, the contribution to table gradient row `r` is
`sum(G[k, :] for k where I[k] == r)`. Repeated indices therefore sum their
contributions. Rows not selected contribute zero for this backward call; any
existing source-gradient accumulation follows `GradientTape` semantics. The
index input receives no gradient. Parameter trainability and the public
`GradientTape` API remain unchanged.

The implementation is one private `Function` in the TF leaf package, using the
existing public core autograd extension point. It does not import Torch
internals or change core behavior. Operation graph construction follows core
`no_grad()` semantics: forward values are still computed, and outputs created
inside `no_grad()` are untracked. That core context is process-global and does
not promise safe overlapping thread or async-task use.

## Independent oracle and negative controls

For table rows `[(1,2), (3,4), (5,6), (7,8)]`, indices `[2,0,2]`, and upstream
rows `[(1,2), (3,4), (5,6)]`, the scalar objective `sum(lookup(W, I) * G)` has
table-gradient rows `[(3,4), (0,0), (6,8), (0,0)]`. Tests independently compute
this scatter-add result and compare every table coordinate with central finite
differences. Controls that replace duplicate accumulation with last-write or
redirect one lookup to the wrong row must fail.

Tests also cover exact large integer validation, fractional/non-finite and
out-of-range inputs, invalid ranks and dimensions, empty input, duplicate
indices, unused rows, output ownership, index mutation after forward, no index
gradient, and public `GradientTape` behavior. Property cases and a separate
bounded fuzz target exercise lookups and scatter-adds over generated tables and
indices.

## Evidence limits

A package-local Warrant file may state bounded lookup and scatter-add model
claims and be executed with the repository's available Warrant compiler. Such
model evidence is independent of Python source and does not bind or prove the
`Function` implementation. Unit, property, fuzz, independent arithmetic,
finite-difference, and negative-control results are implementation evidence;
they are not a source-equivalence proof. Coverage claims must name the measured
files and metric and must not imply branch or whole-package coverage unless
those metrics are actually collected.
