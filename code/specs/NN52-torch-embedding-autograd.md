# NN52: Torch Embedding Autograd

Status: Python `ml-framework-torch` reference contract.

## Scope

This contract defines the lookup and reverse pass for the dense
`ml_framework_torch.nn.Embedding` layer. It does not define sparse gradients,
padding indices, `max_norm`, batched index tensors, or behavior in the
independent Keras and TensorFlow APIs.

## Forward contract

`Embedding(num_embeddings, embedding_dim)` owns a learnable weight matrix with
shape `(num_embeddings, embedding_dim)`. Both dimensions are positive integers;
Python booleans are not integers for this contract.

The call accepts a rank-one `Tensor` of discrete numeric indices. Every value
must be finite and exactly integral. An index in
`[0, num_embeddings)` selects that row. Non-rank-one inputs, non-finite values,
and fractional values raise `ValueError`; integral indices outside the range
raise `IndexError`. An empty index vector is valid and produces shape
`(0, embedding_dim)`.

The result has shape `(len(indices), embedding_dim)`, preserves index order and
the input device label, and owns storage independent from both the input and
weight. Mutating output data after the call does not mutate the weight.

## Reverse contract

The weight is the differentiable input to the lookup. Index values are
discrete: the operation returns no gradient for the indices, including when
the index tensor was created with `requires_grad=True`.

For output gradient `G` and index sequence `i`, the dense weight gradient is

`dW[r, c] = sum(G[k, c] for k where i[k] == r)`.

Repeated indices therefore add all contributions. Rows never selected receive
zero contributions from this backward call; the core engine may add them to an
existing accumulated gradient. The gradient has the weight shape and device. The forward pass
captures index values so later mutation of the caller's index tensor cannot
redirect the reverse pass.

## Independent oracle

For indices `[2, 0, 2]` and upstream rows `[[1, 2], [3, 4], [5, 6]]`, the
expected gradient rows are `[[3, 4], [0, 0], [6, 8], [0, 0]]` for a
four-row table. This oracle is calculated by summing the listed contributions
per row, independent of the implementation's scatter algorithm. A weighted
scalar loss is also checked against central finite differences for every
weight coordinate.

## Evidence and limitations

Package tests must cover output values and shape, repeated and unused rows,
index snapshotting, ownership, valid empty input, malformed inputs, and
finite-difference gradients. Negative controls must show that selecting a
wrong row or replacing duplicate contributions instead of adding them fails
the oracle.

The reverse-pass contract applies when gradient tracking is enabled. The
package-local Warrant and [NN54](NN54-torch-embedding-bounded-warrant.md) now
specify a bounded, one-coordinate integer model for lookup and scatter-add,
including invalid IDs and repeated-row accumulation. Its explicit local
TypeScript evaluator check is model-level property evidence only. There is no
Python tensor-op source binding or discharge path, so this evidence does not
prove that the Python implementation matches the contract. Floating-point
behavior, tensor shape/device/dtype/ownership, autograd graph behavior and
Python exception translation remain outside NN54; the Python tests separately
exercise implementation behavior.
The shared core `Function.apply` path now honors the `no_grad()` state as
specified by [NN53](NN53-gradient-tracking-context.md). Gradient tracking state
is process-global and only synchronous lexical nesting is covered; it is not
thread- or task-local.
CWE-20 applies only to the specified index validation behavior. No memory-
safety, concurrency, or resource-exhaustion claim follows from this contract
alone.

The package TAP runner has 202 cases. Its pre-fix run reproduced the detached
output failure and the silent fractional-index truncation; after the fix, all
202 cases pass. The focused generated property check runs 64 cases. The separate
bounded fuzz target runs 64 mutations (16-byte maximum input), uses
`sys.monitoring`, observed 81 edges and found no crashes. A Python standard-
library `trace` report over the package runner observed 100% executable-line
coverage for `embedding.py` and `test_embedding.py`; this is operation-local
line coverage, not branch or package coverage. Ruff was installed with an
ephemeral `uv run` and passes on the changed Python implementation and tests;
`coverage.py` is not installed in the current environment. The package Warrant
examples parse and execute in `typescript/warrant-compiler`, but no type-check
or Python source binding exists for these tensor operations.
