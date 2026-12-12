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

This fixed ADALINE-style threshold task supersedes an earlier planning sketch
for the regression relation `y = 2*x + 1` with 500 updates. The issue permits a
bounded ADALINE-style task, and this specification fixes that choice at the
contract stage. The sign rule itself completely solves the synthetic task;
training demonstrates the VM lifecycle and is not evidence that learning is
necessary to solve this problem.

## Bounded formats and parse order

Every external byte input is size-checked before UTF-8 decoding, JSON/JSONL
parsing, or VM execution. UTF-8 decoding is strict. JSON objects reject
duplicate and unknown keys; JSON constants `NaN`, `Infinity`, and
`-Infinity` are rejected. JSON nesting is at most 6, each object has at most
24 fields, and each array is limited by its schema. Strings are at most 128
UTF-8 bytes, except the checkpoint's explicitly bounded embedded state bytes;
fields with a smaller or ASCII-only bound enforce that bound as well. Numeric
tokens are at most 24 ASCII bytes. Numeric fields reject
booleans. Integer fields require JSON integer tokens and reject decimal or
exponent tokens; binary64 fields require JSON decimal/exponent tokens and
reject integer-form tokens. Parsed values and all derived values must be
finite. No parser allocates or decodes an input larger than its listed byte
limit.

All JSON formats here use compact UTF-8 with no insignificant whitespace and
require object keys in the order listed in their schema. String escaping
follows the Python JSON serializer with ASCII escaping. Digests cover the
exact bytes, including key order and escaping. This is a local serialization
rule for this Python application, not a cross-language canonical JSON claim.

| Input or output | Maximum bytes | Structural bound |
| --- | ---: | --- |
| Dataset JSONL | 4,096 | Exactly 8 non-empty LF-terminated rows; each line at most 128 bytes |
| Run configuration JSON | 4,096 | Exact schema below; no unbounded arrays |
| Run context JSON | 4,096 | Exact schema below; at most 16 source files and 8 tool records |
| NN58 graph JSON | 4,096 | Exactly 4 nodes and 3 edges |
| NN58 state snapshot | 4,096 | Inherited NN58-v1 strict schema and bound |
| NN59 checkpoint envelope | 16,384 | Exact schema below; inner NN58 snapshot at most 4,096 bytes |
| Bundle inventory JSON | 4,096 | Exactly 2 payload records |
| Complete inference bundle | 16,384 | Exactly 3 files: graph, state, inventory |
| Inference input JSON | 4,096 | At most 8 rows |
| Inference output JSON | 4,096 | At most 8 results |
| Successful run receipt JSON | 32,768 | Exactly 100 training-curve records |
| Complete run output payloads | 77,824 | Exactly 9 named files, including the receipt |

These are local format bounds. They do not establish CWE-400 resource
exhaustion safety or a general safe-parser result. Validation tests cover
values exactly at each byte/count boundary and one byte/item beyond it, plus
duplicate/unknown keys, wrong token kinds, booleans in numeric positions,
non-standard non-finite tokens, and malformed UTF-8/JSON.

## Closed input schemas

The dataset JSONL has one closed record per line, with keys in the exact order
`id`, `partition`, `x`, `target`. `id` is one of the eight IDs in the table
below (ASCII, at most 32 bytes); `partition` is exactly `train`, `validation`,
or `test`; `x` is an integer token in `[-4, 4]` other than zero; and `target`
is an integer token exactly `-1` or `1` matching the task formula. Unknown or
duplicate keys, missing/extra rows, reordered rows, duplicate IDs, a changed
partition, or a target mismatch is rejected. The generator reconstructs the
canonical expected bytes and the runner requires the supplied bytes to match
them exactly after checking the declared dataset digest.

The configuration JSON is one object with exactly these fields:

```text
format: "NN59-config-v1"
dataset_id: "scalar-threshold-v1"
dataset_sha256: 64 lowercase hexadecimal characters
graph_sha256: 64 lowercase hexadecimal characters
learning_rate: binary64 JSON number exactly 0.01
epochs: integer exactly 100
steps_per_epoch: integer exactly 4
schedule_version: "train-order-v1"
acceptance: {test_accuracy: binary64 1.0, minimum_accuracy_delta: binary64 0.25}
```

The nested `acceptance` object has exactly the two listed keys, in the order
shown. Numeric tokens are exactly `0.01`, `100`, `4`, `1.0`, and `0.25` in
their corresponding fields; float fields parse through the binary64 path and
integer fields through the integer path. The configuration digest covers the
exact compact bytes and is not embedded in the configuration itself.

The run-context JSON is an explicit CLI input, never ambient process state.
It has exactly `format`, `run_id`, `source_revision`, `source_files`,
`runtime`, `packages`, and `platform`. `format` is `NN59-context-v1`;
`run_id` matches `[a-z0-9][a-z0-9-]{0,31}` and must be new in the selected
output root; `source_revision` is exactly 40 lowercase hexadecimal
characters. `source_files` is a non-empty array of at most 16 records, each
with exactly `path` and `sha256`; paths are sorted unique slash-delimited
relative ASCII names of at most 128 bytes, contain no backslash, empty, `.` or
`..` component, and each digest
is 64 lowercase hexadecimal characters. `runtime` is an ASCII version string
of at most 32 bytes. `packages` is a sorted unique array of 1 to 8 records,
each exactly `{name, version}` with ASCII names at most 48 bytes and versions
at most 32 bytes. `platform` is an ASCII identifier at most 64 bytes. There
is no timestamp field. Object keys are in the order listed above,
source-file records are sorted by `path`, and package records are sorted by
`name`. The context digest covers its exact compact input bytes; it is an
integrity label, not source binding or attestation.

The graph JSON is the exact NN58 admitted graph, with top-level keys
`format`, `nodes`, and `edges`, and format `NN58-graph-v1`. `nodes` has exactly
four records in order: input `x`, constant `one`, weighted sum `affine`, and
output `y`. Each node has exactly `id` and `annotations`. The annotation maps
are exactly those admitted by NN58: input `{nn.op: input, nn.input: x}`;
constant `{nn.op: constant, nn.value: 1.0}`; weighted sum `{nn.op:
weighted_sum}`; output `{nn.op: output, nn.output: y}`. `edges` has exactly
three ordered records: `x` to `affine` with initial weight `0.0` and
`{nn.trainable: true, nn.param: weight}`; `one` to `affine` with initial
weight `0.0` and `{nn.trainable: true, nn.param: bias}`; and `affine` to `y`
with weight `1.0` and an empty annotation map. Each edge has exactly `from`,
`to`, `weight`, and `annotations`. Graph weight/value fields require finite
binary64 decimal/exponent tokens, and trainability requires a JSON boolean.
No extra node, edge, annotation, property, or key is admitted. The NN58
compiler still performs the authoritative admission and model-ID derivation.
Every graph object uses the field order shown above; node/edge IDs and
annotations appear in the listed order. The only numeric tokens in this graph
are exactly `0.0` and `1.0`.

## Exact checkpoint, receipt, and inference schemas

The checkpoint envelope is a closed JSON object with exactly these fields:

```text
format: "NN59-checkpoint-v1"
dataset_sha256, config_sha256, graph_sha256: lowercase SHA-256 strings
model_id: NN58 compiler-derived lowercase SHA-256 identity
sequence_id: bounded NN58 sequence ID
next_step: integer token in [0, 400]
state_snapshot_utf8: string containing the exact NN58 snapshot JSON bytes
state_sha256: SHA-256 of the UTF-8 snapshot bytes
```

The parser checks the 16,384-byte outer limit, exact keys/types, and the
4,096-byte UTF-8 length of `state_snapshot_utf8` before parsing the nested
NN58 snapshot. It then checks the snapshot digest and verifies every outer
identity/cursor field against the strict NN58 state and this configuration.
No extra field or alternate version is accepted.

The run receipt is a closed JSON object with exactly `format`, `status`,
`run_id`, `context`, `context_sha256`, `dataset_sha256`, `config_sha256`,
`graph_sha256`, `model_id`, `sequence_id`, `epochs`, `training_steps`,
`next_step`, `training_curve`, `baseline`, `train_metrics`,
`validation_metrics`, `test_metrics`, `acceptance`, and `failure`. `format` is
`NN59-receipt-v1`; `status` is `complete` only after all 400 updates and
required evaluations finish; `epochs` and `training_steps` are integer tokens
exactly 100 and 400; `next_step` is integer token 400;
`training_curve` has exactly 100 ordered records `{epoch, mean_loss,
accuracy}`, with integer epoch tokens 1 through 100 and finite binary64
metric tokens. Each metric record is exactly `{mean_squared_error, accuracy,
true_negative, false_positive, false_negative, true_positive}`; count fields
are non-negative integer tokens and metrics are finite binary64 values.
`acceptance` is exactly `{test_accuracy, minimum_accuracy_delta, passed}`;
`passed` is a boolean and the other fields match configuration. Completion
status means the fixed procedure ran to its end; a completed receipt may have
`passed: false` when the synthetic task's acceptance target was missed.
`failure` is null for a complete run. An execution failure before completion
returns a nonzero CLI result and cannot emit a complete receipt. The embedded
`context` uses the exact run-context schema above, and its digest must match.
No unknown/duplicate keys or extra records are accepted. The serializer
checks the 32,768-byte output limit before publishing the receipt.

The inference bundle is three files with exact logical names `graph.json`,
`vm-state.json`, and `inventory.json`. Graph and VM-state limits and schemas
are as specified above. The inventory JSON has exactly `format` and `files`,
with `format` `NN59-inventory-v1`; `files` is exactly two ordered records,
first `{name: graph.json, bytes: integer, sha256: lowercase SHA-256}` and
then `{name: vm-state.json, bytes: integer, sha256: lowercase SHA-256}`.
Every byte count is an integer token in `[1, 4096]`, equals the supplied file
length, and every digest matches.
The inventory does not hash itself. The total three-file input is at most
16,384 bytes; aggregate size is checked before any file is decoded. Extra or
missing files, names, fields, or entries are errors.

Inference input JSON has exactly `format` and `rows`, format
`NN59-inference-input-v1`. `rows` contains 1 to 8 records in request order,
each exactly `{id, x}`. IDs are unique ASCII strings at most 32 bytes; `x` is
an integer token in `[-4, 4]` excluding zero. Inference output JSON has
exactly `format` and `results`, format `NN59-inference-output-v1`. `results`
has one record per input in the same order, each exactly `{id, score,
prediction}`; `score` is a finite binary64 decimal/exponent token and
`prediction` an integer token `-1` or `1` matching the sign rule. The
implementation checks per-file byte limits and row count before decoding,
then checks model identity and every row before invoking the VM.

The run output directory has exactly these nine permitted logical files:
`dataset.jsonl`, `run-config.json`, `graph.json`, `resume-checkpoint.json`,
`vm-state.json`, `inventory.json`, `inference-input.json`,
`inference-output.json`, and `run_receipt.json`. Their individual bounds are
the corresponding limits in the table above and sum to exactly 77,824 bytes.
Any extra, missing, or oversized file makes the run incomplete. The receipt
is the only completion record and is the final atomic publication; its
acceptance boolean separately says whether the task target was met.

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

### Artifact write failure and no-overwrite behavior

Every run uses the caller-supplied `run_id` to create one new run directory
with exclusive-create semantics. If that directory already exists, the run
fails before writing and never overwrites or merges into it. The adapter
writes only the exact logical filenames listed in the run-output allowlist
below. It first writes the bounded non-receipt payload files into that new
directory, then reads the payload files back through the same scoped
capability and checks their bytes, limits, digests, and schemas. The success
receipt is serialized and size-checked in memory, then published last using
one atomic create-only operation at `run_receipt.json`. A receipt is accepted
only when this complete file exists and all referenced payloads validate. The
adapter performs no writes after publishing it.

If any output create, write, close, readback, digest, or validation operation
fails before receipt publication, the process returns failure and no
successful receipt exists. A partial payload or temporary receipt is never
accepted; the atomic create-only operation exposes either no receipt or the
whole receipt. If it commits, the operation reports success, and no later
file operation can invalidate that result. An incomplete directory is
retained as an incomplete attempt; it is never silently cleaned, reused, or
overwritten. A retry must use a different caller-supplied `run_id`. The
narrow output capability grants create/write only beneath the selected run
root, exclusive creation for the run directory and payload files, atomic
create-only publication of the receipt, and readback of those new files; it
grants no overwrite, delete, sibling-path, or general filesystem operation.
If the selected backend cannot provide these operations, the CLI fails before
training.

## Host capabilities and application boundary

The application lives in one small CLI program at
`code/programs/python/scalar-affine-vm-experiment/`; the fixed generated rows
and their README/LICENSE live in
`code/datasets/scalar-threshold-v1/`. The program owns its `BUILD`, README,
changelog, `required_capabilities.json`, tests, and bounded Warrant model. The
pure scheduler, schema checks, baseline, metrics, and receipt construction
remain private modules of this program and accept bytes plus narrow injected
operations. This task adds no reusable experiment-platform package and no new
VM. Dataset bytes remain separate from the consumer so a future package can
reuse the fixture without inheriting its license or ownership.

The pure experiment/scheduler/validation logic accepts data bytes, explicit
run context, and narrow injected output operations. It does not open files,
spawn processes, read the clock, inspect environment variables, use network
access, or acquire random values. The CLI is the only host adapter. Its
`required_capabilities.json` declares only the bounded dataset/config reads
and selected run-artifact operations needed by this experiment, using the
generated narrow interfaces and explicit consumer bindings required by VER00.
The read grant is limited to the dataset, configuration, graph, optional
checkpoint and inference input; the write grant is limited to one
caller-selected run root and its exact logical filenames. It additionally
requires exclusive creation and atomic create-only receipt publication, with
readback of that run's payloads. The CLI must not pass a general filesystem/service
container into the pure runner. Missing, unsupported, or overbroad capability
bindings fail before training. Capability declarations and tests do not
establish OS sandbox confinement.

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
  duplicate-row, leakage, altered-config, duplicate/unknown JSON field,
  wrong JSON numeric-token type, non-finite token, and every byte/count
  boundary and one-over-limit negatives for the listed formats;
- output-backend tests for disk-full/write/close/readback/atomic-receipt
  failures, proving no successful receipt appears on failure and no existing
  run is overwritten;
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
