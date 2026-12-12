# NN59: Reproducible Scalar-Affine VM Experiment

Status: draft

## Purpose and scope

NN59 specifies one small, reproducible lifecycle around the scalar training
step in [NN58](NN58-vm-scalar-affine-training-step.md). The experiment is a
one-dimensional, ADALINE-style threshold classifier. A VM-trained affine
score is classified as negative below zero and positive at or above zero.
This is a practical lifecycle demonstration of a fixed threshold decision;
it is not a claim that this experiment reproduces the historical origin of
threshold logic, nor that it implements a general classifier framework.

The experiment has one deterministic synthetic dataset, one fixed model,
one plain-SGD schedule, one training-only baseline, one versioned data-only
checkpoint, and one offline inference path. The training step, including every
parameter update, must use NN58's existing Neural Graph VM CPU reference.
Torch autograd, a Python optimizer, or a host-computed parameter update is not
an implementation of this contract. The VM remains independent of files,
network access, clocks, environment variables, process state, and random
number generators. Filesystem access belongs only to the small CLI boundary
through explicit narrow host capabilities.

The source lifecycle is staged. Source work begins on the reviewed NN58
implementation and must be revalidated after that dependency merges. Public
artifact distribution and the Forme episode are a later stage and must use
the actual merged source and bytes. This specification does not claim that
the experiment has been trained, that a public artifact exists, or that
Mac/Metal/CUDA or other platforms have been exercised.

## Synthetic task and exact rows

The fixed task is the binary threshold relation:

```text
target(x) = -1 when x < 0
target(x) = +1 when x > 0
score(x) = w*x + b
prediction(score) = -1 when score < 0, otherwise +1
```

Zero is excluded from the input domain, so every label is defined by the
stated rule. The training objective is NN58 squared error on numeric targets
`-1` and `+1`; the app-level threshold is applied only to inference scores.
The model starts with `w = 0.0` and `b = 0.0`. Its two stable NN58 parameter
IDs are `weight` and `bias`.

Dataset version `scalar-threshold-v1` has exactly these integer inputs:

| Partition | Row IDs in scheduler order | Inputs |
| --- | --- | --- |
| train | `train-neg-2`, `train-neg-1`, `train-pos-1`, `train-pos-2` | `-2`, `-1`, `1`, `2` |
| validation | `validation-neg-3`, `validation-pos-3` | `-3`, `3` |
| test | `test-neg-4`, `test-pos-4` | `-4`, `4` |

For each row, the target is computed by the task rule. Row IDs are unique and
the three membership sets are exactly disjoint. The data generator is a
deterministic function with no seed or ambient input; it emits UTF-8 JSON Lines
with one row per line, fixed key order `id`, `partition`, `x`, `target`, no
insignificant whitespace, decimal integer tokens, and one final LF. The rows
are emitted in the table order above. Regeneration must be byte-for-byte
identical. The dataset is synthetic and will be licensed CC0-1.0, with a
dataset-local README describing the formula, generator, schema, row order,
and provenance, plus a license file and a row in `code/datasets/README.md`.

The runner checks every row against the schema and formula, verifies the exact
expected IDs and partition membership, rejects duplicate IDs, rejects
overlapping partitions, and rejects missing or extra rows before training.
These checks establish integrity against the checked-in fixture contract;
they do not authenticate an external author or prove the fixture was produced
by a trusted party. Dataset bytes and the generator source have separate
SHA-256 identities. Digests are integrity checks, not signatures or
attestations.

## Baseline and evaluation boundary

The baseline is a constant classifier whose class is the majority target in
the training partition. Ties select `-1`. The baseline value is fitted once
from train rows only, then frozen. It must never inspect validation or test
targets.

Training receives only the validated train partition. Its API has no
validation/test argument, and the fixed run has no early stopping, metric-based
checkpoint selection, hyperparameter search, or feedback from held-out rows.
After the fixed schedule completes and the model state is frozen, a separate
evaluation call may use validation rows and then test rows. Evaluation uses
the NN58 stateful inference route and cannot mutate the training state.

Report mean squared error and threshold accuracy for the model and the
train-only baseline on train, validation, and test, along with the confusion
counts for held-out predictions. Held-out values are unavailable to the
training scheduler and cannot change parameters, schedule, or configuration.
The fixed acceptance target is 100% test accuracy and a test accuracy at least
0.25 greater than the train-only majority baseline. This is a finite check of
this synthetic task and is not a generalization guarantee.

## Fixed training program

The configuration is versioned data with exactly the following values:

```text
dataset: scalar-threshold-v1
model: NN58 scalar affine, initial weight=0.0, initial bias=0.0
loss: (score - target)^2, with NN58's stated derivative convention
optimizer: NN58 plain SGD, learning_rate=0.01
epochs: 100
steps per epoch: 4
sample order per epoch: train-neg-2, train-neg-1, train-pos-1, train-pos-2
total training steps: 400
shuffle, randomness, early stopping: none
```

The schedule maps global step `s` in `[0, 400]` to epoch and train-row index
using integer division and remainder by four. For `s < 400`, the scheduler
itself selects the row ID, `x`, and target from the train partition and passes
the corresponding finite floats to NN58 with sequence ID and position
consistent with `s`. At `s = 400`, the run is complete and no sample is
selected. The application derives a bounded NN58 sequence ID from the dataset
digest, configuration digest, and scheduler version; it verifies the cursor
and the application schedule agree before every step. It must never accept a
caller-supplied row ID or sample payload as a substitute for scheduler
selection.

At each completed epoch, the runner records training-only loss and accuracy
from the observed per-step results. It performs no validation or test
evaluation while training. The fixed schedule and decision rule are not
modified in response to any result. If the target acceptance is not met, the
receipt records failure; the runner does not silently retry with another
learning rate, data split, initialization, or row order.

## Reproducibility identities and run receipt

The configuration file uses a versioned, strict schema and fixed canonical
UTF-8 JSON bytes. It names the task/dataset version and SHA-256, exact row IDs
and partition membership, generator version, model graph identity, initial
parameter IDs and values, loss, learning rate, epoch count, order, scheduler
version, and metrics. Unknown or duplicate fields, non-finite values, booleans
in numeric fields, extra IDs, wrong partitions, and unsupported versions are
errors before the first VM step.

Each run receipt records:

- receipt and configuration schema versions;
- source revision plus SHA-256 values for the application source inputs;
- Python and relevant package/tool versions and the named execution platform;
- dataset byte digest, generator identity, exact row IDs, and the three split
  identities;
- configuration digest, NN58 model ID, parameter IDs, sequence ID, fixed
  schedule, and actual next-sample cursor;
- the inspected NN58 instruction trace or its exact digest and the identity
  of the existing CPU VM executor used;
- per-epoch training metrics, frozen-state train/validation/test metrics,
  train-only baseline metrics, confusion counts, and whether the fixed
  acceptance target passed;
- checkpoint and offline-inference bundle identities, and any failure.

The runner receives source/tool identity values as explicit run context; it
does not obtain them through ambient Git, environment, or process inspection.
Recorded hashes allow byte-integrity checks, but they are not signed
attestations, runtime source binding, or proof that the named source produced
the run. No receipt hashes itself. The bundle inventory hashes payload files
and excludes the inventory file; the receipt may record the inventory digest
without being included in that digest. This removes circular hash
definitions.

## Checkpoint, resume, and inference bundle

The checkpoint is a bounded, versioned, data-only envelope around the NN58
snapshot. It contains the exact dataset, configuration, graph/model, and
scheduler identities; the fixed learning rate; the declared train sequence;
the global next-step cursor; and the NN58 state snapshot. A checkpoint is
written only after a completed step, when NN58's gradient buffers are zero.
The outer cursor, sequence ID, learning rate, model ID, and parameter IDs must
match the inner NN58 snapshot and the verified schedule. The envelope is
limited to 16 KiB. Restore rejects malformed or oversized bytes, duplicate
or extra keys, unsupported versions, altered dataset/config/model/order
identity, invalid IDs or types, non-finite values, an out-of-range cursor,
and cursor/order disagreement before constructing a runnable state. It uses
no pickle, executable deserialization, or custom object hooks. Failed restore
does not mutate another state.

The resume demonstration checkpoints at global step 137. An uninterrupted
run and a fresh Python process restoring that checkpoint must select the same
next row and produce identical NN58 serialized state and step outputs after
one next step, then reach the same final state after the remaining fixed
schedule. This exact comparison is within the same pinned Python/runtime
configuration; it makes no cross-version or cross-platform floating-point
reproducibility claim. The application, not NN58's caller-supplied cursor,
checks that each actual row is selected from the declared dataset order.

The offline inference bundle contains only the admitted graph description,
the verified model identity, and an owned data-only parameter snapshot. The
consumer recompiles the admitted graph with NN58 and restores the matching
parameters; it does not deserialize code or use the training scheduler. Its
predictions are compared with the NN58 stateful inference route before any
public distribution. It requires only this repository's Python packages and
does not claim browser inference.

## Host capabilities and application boundary

The pure experiment/scheduler/validation logic accepts data bytes, explicit
run context, and narrow injected output operations. It does not open files,
spawn processes, read the clock, inspect environment variables, use network
access, or acquire random values. The CLI is the only host adapter. Its
`required_capabilities.json` declares only the bounded dataset/config reads
and selected run-artifact writes needed by this experiment, using generated
interfaces and explicit consumer bindings under VER00. The CLI must not pass
a general filesystem/service container into the pure runner. Missing or
overbroad capability bindings fail before training. Capability declarations
and tests do not establish OS sandbox confinement.

All artifact paths are relative logical names inside one caller-selected run
directory; the adapter resolves them with the repository's scoped filesystem
capability and rejects traversal, absolute names, links or path replacement
outside that scope. The pure runner handles bytes and logical artifact names,
not native paths, descriptors, or host file objects.

## Validation and security obligations

The application package must provide:

- public CLI integration tests that execute all 400 updates through the
  admitted NN58 VM module, retain an inspected trace, and fail if the
  optimizer update is substituted by host arithmetic;
- independent exact/rational vectors for the affine score, squared loss,
  majority baseline, threshold decision, and confusion counts;
- tests for the specified outcome, training-only baseline, fit/evaluation
  separation, exact row identity and order, zero input rejection, and
  train/validation/test disjointness;
- a saved-checkpoint fresh-process continuation test at step 137, plus exact
  offline inference parity;
- malformed, tampered, oversized, wrong-identity, wrong-cursor/order,
  duplicate-row, leakage, and altered-config negatives;
- bounded reproducible property/fuzz cases for partition, cursor-to-row
  selection, receipt/checkpoint schemas, and inference inputs, with explicit
  seeds/case budgets;
- an executable negative control that replaces the VM update with a wrong
  derivative/update and is rejected by an independent numerical oracle;
- scoped package tests, Ruff on every changed Python file after the final
  test edit, and line/branch coverage reports with source scope and uncovered
  cases stated separately;
- a package-local Warrant model of the bounded integer scheduler/partition
  projection, with selected claim samples and a faulty model control.

The bounded CWE-20 obligation applies to input validation at row/config
parsing, partition membership and row identity, scheduler/cursor mapping,
checkpoint/inference envelope restore, and logical artifact-name validation.
Negative controls exercise these boundaries. The explicit 16 KiB envelope
limit is a local parser resource bound; it does not establish CWE-400
resource-exhaustion safety or class-wide absence. Hash checks establish only
the checked bytes' digest consistency. Warrant validates only its bounded
integer model, not Python behavior, VM source binding, binary64 arithmetic,
security classes, or the actual training run. Property/fuzz budgets do not
prove all possible inputs safe. No SAT, source-proof, signature, general
framework, cross-language, or platform-wide result is implied.

## Public artifact and Forme delivery stage

After the NN58 dependency is merged and the exact current code and artifact
bytes pass review, the release stage must select and document one durable
public location, version, digest, retention/replacement policy, and license
for the synthetic data and learned parameter bundle. It must publish the
accepted receipt, data/config/model bundle, verify the actual re-downloaded
bytes, and run offline inference from those bytes. Add a static Forme blog
post using the exact authored-input registration, identity sidecar, required
deterministic assets, accessibility/mobile checks, and existing Pages
pipeline. Link the public receipt and hashes, state the exact CPU environment,
and describe unsupported claims. The post remains static; no browser runtime
is promised. No public artifact, post, or publication is part of the
specification-only stage.

## Non-goals and limits

This contract does not add a general experiment framework, multiple tasks,
architectures, datasets, optimizers, frameworks, languages, backends,
accelerators, external/real-world data, interactive web training/inference,
or a new virtual machine. It makes no Mac/Metal/CUDA, distributed, real-world
generalization, cross-platform float identity, signed provenance, source
proof, or broad CWE claim. Historical threshold logic remains context; this
small ADALINE-style experiment is an engineering lifecycle example, not a
claim about the first stage of the broader learning journey.
