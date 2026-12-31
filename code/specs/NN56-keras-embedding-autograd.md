# NN56: Keras-style Embedding Lookup and Gradient Semantics

Status: contract for `ml-framework-keras.layers.Embedding`.

## Scope

NN56 specifies the existing Python Keras-style embedding layer and its public
`Sequential.fit` training path. It does not change the TensorFlow-style or
Torch-style embedding layers, add a generic gather operation to
`ml-framework-core`, or restrict the shapes accepted by this Keras API.

The current layer accepts any shape supported by core `Tensor`, including a
scalar index, vectors, matrices, and tensors with empty dimensions. It flattens
the index data in the tensor's existing order for lookup, then appends
`output_dim` to the input shape. A scalar input therefore produces shape
`(output_dim,)`; input shape `(batch, sequence)` produces
`(batch, sequence, output_dim)`.

## Constructor and index contract

`input_dim` and `output_dim` are positive exact Python integers; booleans and
other numeric types are rejected. Each index is either an exact Python integer
or a finite integral Python float. Booleans and other value types raise
`TypeError`; fractional and non-finite floats raise `ValueError`. Finite
integral values outside `[0, input_dim)` raise `IndexError`. Arbitrarily large
Python integers are range-checked without converting them to float. Rejected
indices raise `IndexError` with a bounded diagnostic (at most 80 characters)
that never decimal-formats the rejected value or an arbitrary-size dimension.
The integer-to-string digit guard remains enabled and unchanged. The layer
adds no batch-rank restriction, arbitrary vocabulary cap, or output-size cap.

An input tensor with no elements is valid. Its output contains no values and
has shape `inputs.shape + (output_dim,)`; backward returns a dense all-zero
embedding-table gradient for that call.

## Forward and backward

For the embedding table `W` with shape `(input_dim, output_dim)`, flatten the
input indices in their existing order to `I`. The output is a new owned tensor
whose block for each flattened position `k` is `W[I[k], :]`, reshaped to
`inputs.shape + (output_dim,)`. Mutating the output does not mutate the table.

The forward pass snapshots the validated integer rows. Later mutation of the
caller-owned index tensor cannot redirect the backward pass. For each selected
row `r`, its gradient is the sum of upstream output blocks whose saved index
was `r`. Duplicate indices add their contributions; unselected rows contribute
zero to that call's dense weight gradient. Embedding indices are discrete and
receive no gradient. The layer reuses the core autograd `Function` extension
point; it does not change core behavior. Under the core `no_grad()` context,
lookup values are still computed and the output has no graph. The inherited
context is process-global and provides no thread- or task-local guarantee.

## Public training behavior

A `Sequential` model containing only an `Embedding` layer can be compiled with a
supported optimizer and loss, then trained with `fit`. The public fit path must
backpropagate through the embedding lookup and update the selected table rows.
The lookup must not detach the table and make `fit` fail at `loss.backward()`.

## Independent oracles and negative controls

Tests independently compute lookup blocks and scatter-add gradients with list
arithmetic. A repeated-index example must compare every table-gradient
coordinate with central finite differences. Property-generated index shapes
and values exercise the same oracle; a separate bounded fuzz campaign checks
lookup and scatter behavior. Last-write duplicate accumulation and redirecting
an index to the wrong row must each be detected by a negative control.

Regression tests also cover scalar, vector, matrix, empty shapes, exact and
huge integer inputs, fractional/non-finite and out-of-range values, invalid
dimensions, output ownership, index snapshotting, no index gradient, no-grad
forward values, and the public optimizer/training path.

## Evidence limits

The issue-level CWE-20 applicability is limited to exact dimension and index
validation described above. This does not establish class-wide input safety.
The package-local Warrant model covers bounded scalar row contributions only;
it is a separate oracle, not a Python binding, and does not cover tensor
shapes, validation, mutation snapshots, optimizer integration, source
equivalence, or Python mutant behavior. The Python negative-control tests are
the evidence that the implementation rejects the specified mutants. Unit,
property, fuzz, finite-difference, and negative-control results are
implementation evidence, not a source proof. No CWE-400 resource bound,
concurrency guarantee, native-memory claim, or broader CWE claim follows from
this contract.

## Reproducible bounded model runner (21306 local prerequisite)

The package-local development command is `node tools/validate_embedding_model.mjs
<compiler-dist/index.js>`, run from this package directory. The explicit compiler
module is a trusted qualification input, not executable untrusted model data.
The CLI alone reads this package's exact Warrant file, imports that explicitly
selected compiler and prints one JSON report after every check is admitted.
A pure helper receives text and parser/evaluator functions; it acquires no host
services. Python BUILD and BUILD_windows remain independent of Node.

The deterministic policy is seed **20261213**, **128 samples** per claim. This
new committed policy does not reconstruct the seed of historical manual runs.
Admission requires exactly these six examples, independent of result order:
`selected_row_receives_gradient`, `unselected_row_receives_zero`,
`negative_upstream_is_preserved`, `zero_upstream_stays_zero`,
`repeated_lookup_contributions_sum`, `empty_lookup_has_no_contribution`; and
the claim `contribution_matches_model`. Names and example/claim kinds must both
match. Empty, missing, extra, duplicate, renamed, downgraded or malformed checks,
contradictory verdicts, and any correct-host failure are rejected. Each actual
evaluator invocation receives the fixed policy; an observer test detects drift.

An independent host accumulates one upstream event into one of two row buckets
and then reads the requested bucket. A separately supplied all-zero host is the
actual faulty control. Its four required semantic failures are the selected-row,
negative-upstream and repeated-contribution examples, plus the contribution
claim. The remaining examples must pass. Example failures use
`example-mismatch`, claim failures use `claim-counterexample`; unrelated errors,
parser/import/evaluator exceptions, wrong failure identities and escaped or
unapplied controls cannot substitute for those failures. No report is printed
if the control is not rejected in that way.

Tests invoke the real CLI/compiler on genuine model edits and use narrow
forwarding evaluators for malformed transcript controls. Tests first pre-parse
model fixtures where needed so invalid syntax cannot masquerade as admission
rejection. Scoped Node coverage measures only the pure helper; it does not
establish CLI filesystem/process, compiler dependency or whole-package coverage.
The development CLI/tests use manually selected host bindings; generated
capability interfaces, whole-dependency effect analysis and OS confinement are
not yet provided for these development tools. There are no new runtime grants.

NN64 specifies issue21306's registry, Go selector, shared Node model job and
required metadata/roll-up adoption as the next layer over this model contract.
The admitted scalar integer model remains separate from
Python Function, shape/index validation, snapshots, optimizer behavior, binary64,
SAT/typechecking, native safety and any class-wide CWE claim.
