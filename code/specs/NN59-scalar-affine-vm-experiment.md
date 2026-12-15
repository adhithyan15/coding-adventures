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
32 fields, and each array is limited by its schema. Strings are at most 128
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
| Run context JSON | 4,096 | Exact schema below; at most 16 source files and 8 package records |
| NN58 graph JSON | 4,096 | Exactly 4 nodes and 3 edges |
| NN58 instruction trace JSON | 8,192 | Exactly 18 ordered instructions |
| NN58 state snapshot | 4,096 | Inherited NN58-v1 strict schema and bound |
| NN59 checkpoint envelope | 32,768 | Exact schema below; inner NN58 snapshot at most 4,096 bytes; at most 100 completed-epoch records and one partial record |
| Bundle inventory JSON | 4,096 | Exactly 2 payload records |
| Complete inference bundle | 16,384 | Exactly 3 files: graph, state, inventory |
| Inference input JSON | 4,096 | At most 8 rows |
| Inference output JSON | 4,096 | At most 8 results |
| Complete run receipt JSON | 32,768 | Exactly 100 training-curve records |
| Complete run output payloads | 102,400 | Exactly 10 named files, including the receipt |

These are local format bounds. They do not establish CWE-400 resource
exhaustion safety or a general safe-parser result. Validation tests cover
each reachable valid byte/count boundary and one byte/item beyond it. Where a
fixed canonical schema cannot produce a valid value at the maximum byte size,
an exact-limit payload must pass the size preflight and then fail for its
schema reason; a one-over-limit payload must fail at size preflight before
decoding. Tests must not invent schema-valid maximum-size states. Also cover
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

The configuration intentionally omits redundant row arrays, generator source
hashes, initial parameter values, parameter IDs, model IDs, and metric
results. `dataset_id` plus the matching SHA-256 and canonical dataset bytes
derive generator version, all eight IDs, partition membership, and target
values. `graph_sha256` plus the exact admitted graph and NN58 compilation
derive the model ID, parameter IDs, and initial values. NN58-v1 fixes the
loss/gradient convention. `schedule_version`, the dataset identity, and the
fixed order below derive the sequence ID and every scheduled sample. Metrics
are run results and appear in the receipt, not the configuration. A mismatch
between any derived value and its source bytes rejects the configuration
before a VM step.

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

The source list must include
`code/datasets/scalar-threshold-v1/generate.py` and
`code/packages/python/neural-graph-vm/src/neural_graph_vm/__init__.py`, plus
every application Python source file used by the run. The generator identity
is the fixed string `scalar-threshold-generator-v1`; its source digest is the
digest entry for the generator path. The executor identity is
`neural-graph-vm/python-cpu-reference/NN58-v1`; its source digest is the entry
for the VM path. These source paths are identity records only and do not grant
filesystem reads. The total source-file count remains at most 16; if the
required executable source set exceeds that bound, the contract must be
revised before implementation. The recorded set also includes every Python
source file loaded from the program and its local runtime dependency closure
for that run; this is a supplied identity list, not a claim that the runner
independently observed or cryptographically bound those imports.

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

The training instruction trace is stored as `instruction-trace.json`, a
closed JSON object with exact keys `format`, `executor_id`, `model_id`,
`parameter_ids`, `instruction_count`, and `instructions`. Its format is
`NN59-trace-v1`, executor ID is the fixed NN58 CPU reference name above,
parameter IDs are exactly `weight`, `bias` in that order, and instruction
count is integer token 18. `instructions` is the exact compiled NN58
`train_step` sequence, with opcodes in this order:
`LOAD_INPUT`, `LOAD_PARAM`, `MUL`, `LOAD_PARAM`, `ADD`, `STORE_OUTPUT`,
`LOAD_TARGET`, `SUB`, `MSE`, `SAVE_TAPE`, `GRAD_SEED`, `GRAD_OP`, `GRAD_OP`,
`ACCUM_GRAD`, `ACCUM_GRAD`, `PREPARE_SGD`, `PREPARE_SGD`, `APPLY_SGD`.
Each instruction object has exactly these fields, in order: `op`, `dst`,
`input_name`, `output_name`, `edge_id`, `value`, `left`, `right`, `inputs`,
`input`, `activation`, `source_node`, `source_edge`, `parameter_id`. Every
field absent from the compiled instruction is serialized as null. String
values are ASCII at most 64 bytes; `inputs` is null or an array of at most 4
such strings; `value` is null or a finite binary64 decimal/exponent token.
The trace must equal the NN58 module's inspectable instruction sequence, not a
host-authored substitute. Its digest is SHA-256 of these exact compact bytes.
The 8,192-byte ceiling exceeds the measured 4,439-byte serialization of this
exact 18-instruction template with all 14 fields per instruction and the two
parameter IDs. The measurement used reviewed NN58 dependency
`5fe8286165694c21d048aae9c7c21fc9a97852c9` and source file SHA-256
`cab99bde196c546b4942afed2fbd089db5e1a72a19e5a7fc109104a531eb101d`; see
`21271-nn59-instruction-trace-sizing-20261212T232100Z.json` in the warehouse
receipts. This static sizing is tied to the admitted template; the
implementation must enforce the byte cap before publication and test the
exact serialized trace size.

## Exact checkpoint, receipt, and inference schemas

The checkpoint envelope is a closed JSON object with exactly these fields:

```text
format: "NN59-checkpoint-v1"
dataset_sha256, config_sha256, graph_sha256: lowercase SHA-256 strings
model_id: NN58 compiler-derived lowercase SHA-256 identity
sequence_id: bounded NN58 sequence ID
next_step: integer token in [0, 400]
completed_epoch_prefix: ordered array of completed online epoch accumulators
partial_epoch_accumulator: null or the current incomplete epoch accumulator
state_snapshot_utf8: string containing the exact NN58 snapshot JSON bytes
state_sha256: SHA-256 of the UTF-8 snapshot bytes
```

The parser checks the 32,768-byte outer limit, exact keys/types, prefix-array
count, and the 4,096-byte UTF-8 length of `state_snapshot_utf8` before parsing
the nested NN58 snapshot. Prefix and partial numeric values obey the common
24-byte numeric-token and strict binary64/integer token rules. A conservative
compact-JSON size calculation uses the maximum 24-byte squared-error sum, the
actual 1-to-3 digit epoch values, one-digit bounded confusion counts, and a
threefold allowance for escaping the 4,096-byte embedded snapshot. The 100
completed-record case is only possible at step 400 and has no partial record:
its record bodies total 13,092 bytes, plus 99 array commas (13,191 bytes),
and 13,193 bytes including the array brackets. If a partial record exists,
there are at most 99 completed records; at step 399, the completed array
contents are 13,058 bytes plus brackets (13,060 bytes), and the partial record
is at most 149 bytes. The fixed envelope header, including 64-character
hashes and the 64-byte sequence-ID maximum, contributes 623 bytes with an
empty array, null partial, and empty snapshot placeholders. Replacing those
placeholders and allowing 3 x 4,096 bytes for embedded-snapshot escaping gives
maximum envelope sizes of 26,102 bytes at step 400 and 26,114 bytes at step
399. Both fit the
32,768-byte cap. This is a format-size bound, not a claim about runtime
behavior. The implementation enforces the outer cap before parsing. It then
checks the snapshot digest and verifies every outer identity/cursor field
against the strict NN58 state and this configuration. No extra field or
alternate version is accepted.

The checkpoint directly carries the dataset, configuration, graph and
compiler-derived model identities, sequence identity, cursor, exact VM state
bytes, and prefix accumulators. It does not repeat generator version, row IDs,
split membership, parameter IDs, initial parameter values, learning rate, or
schedule version: restore reads the bounded dataset/config/graph inputs and
derives those values using the rules above, then compares model ID, sequence
ID, cursor, parameter IDs, values, and learning rate with the inner NN58
snapshot. The config's dataset and schedule identities determine the train
row order. Restore fails before constructing state if any direct or derived
identity disagrees.

`completed_epoch_prefix` contains exactly `floor(next_step / 4)` records, up
to 100. Each record is a closed object with keys in this order:
`epoch`, `squared_error_sum`, `true_negative`, `false_positive`,
`false_negative`, `true_positive`. Epochs are exactly `1..floor(next_step/4)`;
each sum is a finite nonnegative binary64 JSON number, and the four integer
counts are in `[0,4]` and sum to 4. The completed epoch metric in the receipt
is derived as `mean_squared_error = squared_error_sum / 4` and accuracy from
these exact counts. The sum is the left-to-right sum of the four observed
NN58 pre-update step losses for that epoch.

`partial_epoch_accumulator` is null exactly when `next_step` is a multiple of
4 (including 400). Otherwise it is a closed object with keys in this order:
`epoch`, `sample_count`, `squared_error_sum`, `true_negative`,
`false_positive`, `false_negative`, `true_positive`. Its epoch is
`floor(next_step/4)+1`, sample count is `next_step mod 4` in `[1,3]`, the sum
is finite and nonnegative, and its integer counts are in `[0,sample_count]`
and sum to `sample_count`. At `next_step=137`, the checkpoint therefore has
34 completed records and an epoch-35 partial accumulator for one observed
sample (global step 136). The next VM call is global step 137. When the epoch
finishes, the runner combines the accumulator with the remaining observed VM
results and appends exactly one completed prefix record.

The producer creates these accumulators only from the actual loss and
prediction values returned by each NN58 training call; it never fabricates
missing prefix values or replays the prefix on restore. On resume, the new
process uses the stored completed-prefix aggregates for the receipt curve and
continues with actual VM calls from `next_step`. The receipt's full 100-epoch
curve and final metrics must match an uninterrupted run; run-specific fields
such as a new `run_id` need not make the entire receipt byte-identical. The
checkpoint can validate schema, finite sums, count consistency, exact cursor
relation, and epoch order. Since the checkpoint is data-only and has no
signature, a consumer cannot cryptographically prove that a self-consistent
prefix was actually observed by the VM; that provenance is established by
producer execution tests that capture and compare every VM return against the
serialized accumulators. Hashes remain integrity labels, not attestations.

The run receipt is a closed JSON object with exactly these fields in order:
`format`, `status`, `run_id`, `context`, `context_sha256`, `dataset_id`,
`dataset_sha256`, `generator_id`, `generator_source_sha256`, `partition_ids`,
`config_sha256`, `graph_sha256`, `model_id`, `parameter_ids`, `sequence_id`,
`schedule_version`, `epochs`, `training_steps`, `next_step`,
`instruction_trace_sha256`, `instruction_count`, `vm_executor_id`,
`vm_executor_source_sha256`, `training_curve`, `baseline`, `train_metrics`,
`validation_metrics`, `test_metrics`, `checkpoint_sha256`,
`inference_bundle_inventory_sha256`, `acceptance`, and `failure`.
`format` is `NN59-receipt-v1`; `status` is `complete` only after all 400
updates and required evaluations finish; `run_id` and `context` match the
explicit run context; `context_sha256` hashes its canonical bytes. Dataset
and generator IDs are the fixed strings above; generator source digest equals
the context entry for `code/datasets/scalar-threshold-v1/generate.py`.
`partition_ids` is exactly `{train, validation, test}` with the eight row IDs
in the table and each partition's declared order. `dataset_sha256` is the
canonical rows digest. `config_sha256` and `graph_sha256` hash the exact input
bytes; `model_id` is the compiler-derived graph identity; `parameter_ids` is
exactly `weight`, `bias` in that order. `sequence_id` and
`schedule_version` match the fixed scheduler. Epochs, steps and cursor are
integer tokens exactly 100, 400, and 400. `instruction_trace_sha256` hashes
`instruction-trace.json`; `instruction_count` is integer token 18.
`vm_executor_id` is the exact executor identity above and
`vm_executor_source_sha256` equals the matching context source-file digest for
`code/packages/python/neural-graph-vm/src/neural_graph_vm/__init__.py`.
`training_curve` has exactly 100 ordered records `{epoch, pre_update_metrics}`;
epoch tokens are 1 through 100 and each nested metric uses the closed metric
schema in the Baseline and evaluation section with four pre-update samples.
`baseline` uses the closed schema defined in that section; train, validation,
and test model fields are frozen-state metric records. `checkpoint_sha256`
hashes `resume-checkpoint.json` and
`inference_bundle_inventory_sha256` hashes `inventory.json`. `acceptance` is
exactly `{test_accuracy, minimum_accuracy_delta, passed}`; its numeric fields
match configuration and `passed` is a boolean. Completion status means the
fixed procedure ran to its end; a completed receipt may have
`passed: false` when the task target was missed. `failure` is null exactly
when `passed` is true; otherwise it is exactly `{stage, code}`, with `stage`
equal to `acceptance` and `code` exactly `both_acceptance_targets_missed`.
With two balanced test rows and the fixed majority baseline, a missed target
fails both acceptance comparisons. An
execution failure before completion returns a nonzero CLI result and cannot
emit a complete receipt. No unknown/duplicate keys or extra records are
accepted. The serializer checks the 32,768-byte output limit before
publishing the receipt.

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

Offline inference also requires an explicit `--expected-inventory-sha256`
argument containing 64 lowercase hexadecimal characters. The loader reads
all three bundle files, checks their aggregate byte limit, hashes the exact
`inventory.json` bytes, and compares that digest to this expected value before
parsing any of the three files. It then validates the inventory schema and
both listed payload digests. Thus graph and state bytes are verified against
the inventory, and the inventory bytes against the caller-supplied receipt or
release digest. Without that independently supplied expected digest, the
loader rejects the request. The digest is integrity evidence only; it does
not authenticate who supplied the expected value.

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

The run output directory has exactly these ten permitted logical payload
files, plus at most one private publisher staging handle during or after
publication cleanup:
`dataset.jsonl`, `run-config.json`, `graph.json`, `resume-checkpoint.json`,
`instruction-trace.json`, `vm-state.json`, `inventory.json`,
`inference-input.json`, `inference-output.json`, and `run_receipt.json`. Their
individual bounds are the corresponding limits in the table above and sum to
exactly 102,400 bytes.
Any extra, missing, or oversized logical payload file makes the run
incomplete. A remaining `.nn59-private-stage-*.tmp` is permitted only when it
is the single owned handle left by a reported postcommit cleanup failure; it
is not a logical payload and is not accepted as the receipt. The receipt is
the only completion record and becomes visible at the atomic no-replace link
linearization point; its acceptance boolean separately says whether the task
target was met.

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
evaluation call may use validation rows and then test rows. It uses the
frozen-parameter forward bridge described below; it cannot execute training
updates or mutate the restored training state.

Report mean squared error and threshold accuracy for the model and the
train-only baseline on train, validation, and test, along with the confusion
counts for held-out predictions. Held-out values are unavailable to the
training scheduler and cannot change parameters, schedule, or configuration.
The fixed acceptance target is 100% test accuracy and a test accuracy at least
0.25 greater than the train-only majority baseline. This is a finite check of
this synthetic task and is not a generalization guarantee.
`acceptance.passed` is computed as both exact rational comparisons:
`model_test_correct / 2 >= test_accuracy` and
`model_test_correct / 2 - baseline_test_correct / 2 >= minimum_accuracy_delta`.
The reported decimal accuracies are derived from the same integer counts and
do not decide the threshold through a rounded display value.

Every metric record is a closed object with exactly these fields in this
order: `row_count`, `mean_squared_error`, `accuracy`, `true_negative`,
`false_positive`, `false_negative`, `true_positive`. `row_count` and the four
confusion counts are integer tokens; for an epoch-online or train metric,
`row_count` is exactly 4, and for validation/test it is exactly 2. Each count
is in `[0, row_count]`, and the four counts sum to `row_count`.
`mean_squared_error` and `accuracy` are finite binary64 decimal/exponent
tokens. For rows with targets `t_i` and scores `s_i`,
`mean_squared_error = sum((s_i - t_i)^2) / row_count`; prediction is `+1` for
`s_i >= 0` and `-1` otherwise; `accuracy = (true_positive + true_negative) /
row_count`. MSE terms are accumulated left-to-right in the declared row order
using binary64 arithmetic; accuracy comes from exact integer counts and is
then serialized as binary64. Confusion counts compare that prediction with the target using
these exact meanings: true negative is target `-1`/prediction `-1`; false
positive is target `-1`/prediction `+1`; false negative is target `+1`/
prediction `-1`; true positive is target `+1`/prediction `+1`. Baseline scores
equal its single fitted class, so the same formulas apply.

The closed baseline object has exactly `fit_partition`, `fitted_class`,
`train`, `validation`, and `test`. `fit_partition` is exactly `train`;
`fitted_class` is the train-only majority target in `{-1, +1}`, with ties
selecting `-1`; the three remaining fields are metric records with the row
counts above. This records the fitted class and all baseline partition
metrics without exposing held-out targets to fitting. This dataset has a
train tie, so the fitted class is `-1`; because test has one row per class,
the baseline test accuracy is exactly `1/2`.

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
selected. The application derives the sequence ID exactly as
`"nn59-" + hex(SHA-256(b"NN59-sequence-v1\0" || raw_dataset_sha256 ||
raw_config_sha256 || b"train-order-v1"))[:24]`, where both `raw_*_sha256`
values are the 32 digest bytes, not their hexadecimal text. This identifier
fits NN58's sequence bound and unambiguously binds the dataset, config and
schedule version. The runner verifies the cursor and application schedule
agree before every step. It must never accept a caller-supplied row ID or
sample payload as a substitute for scheduler selection.

At each completed epoch, the runner records a `pre_update_metrics` record from
the four observed NN58 step results. Each returned prediction and loss is the
VM's forward value before that sample's parameter update. The online epoch
curve is therefore distinct from frozen-state evaluation after an epoch or
after the full schedule. In epoch 1, the first pre-update score is zero and
classifies as `+1` for target `-1`; the four pre-update samples have accuracy
`3/4`. The frozen state after epoch 1 has train accuracy `4/4`. The full
schedule's `train_metrics` is measured only after step 400 using the final
frozen state.

Training performs no validation or test evaluation and uses no held-out
feedback. The fixed schedule and decision rule are not modified in response
to any result. If the acceptance target is not met, a complete receipt records
`acceptance.passed: false`; the runner does not silently retry with another
learning rate, data split, initialization, or row order.

## Reproducibility identities and run receipt

The configuration file carries only the exact fields in its schema. Row IDs,
partition membership, and generator version derive from the verified
`dataset_id` and byte-identical dataset. Initial parameter IDs/values and
model ID derive from the verified graph bytes and NN58 compilation. Loss
semantics derive from NN58-v1. Sample order derives from the configuration's
`schedule_version`, exact dataset rows, epoch count, and steps per epoch.
Metrics are outputs, not configuration values. Unknown or duplicate fields,
non-finite values, booleans in numeric fields, extra IDs, wrong partitions,
and unsupported versions are errors before the first VM step.

Each run receipt records:

- receipt and configuration schema versions;
- source revision plus SHA-256 values for the application source inputs;
- Python and relevant package/tool versions and the named execution platform;
- dataset/generator identity and source digest, dataset byte digest, exact row
  IDs, and the three ordered split identities;
- configuration digest, graph digest, NN58 model ID, ordered parameter IDs,
  sequence ID, schedule version, and actual next-sample cursor;
- the retained inspected NN58 instruction trace digest and instruction count,
  executor identity and executor source digest. The trace is the compiled
  program sequence, not a dynamic event trace; VM call instrumentation and the
  400 observed step outcomes are test evidence, not source attestation;
- per-epoch training metrics, frozen-state train/validation/test metrics,
  train-only baseline metrics, confusion counts, and whether the fixed
  acceptance target passed;
- checkpoint digest, inference-bundle inventory digest, acceptance result,
  and any completed-run failure field.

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
snapshot. Its closed outer schema directly carries dataset, configuration,
graph, model, sequence, cursor, and snapshot-byte identities as listed above.
Learning rate, ordered train rows, parameter IDs, and parameter values are
derived from the validated config, dataset, admitted graph, and inner NN58
snapshot; they are deliberately not duplicate envelope fields. A checkpoint
is written only after a completed step, when NN58's gradient buffers are
zero. Restore compares every directly carried identity and cursor with those
independently derived values and the inner snapshot before constructing a
runnable state. The envelope is limited to 32 KiB. Restore rejects malformed
or oversized bytes, duplicate or extra keys, unsupported versions, altered
dataset/config/model/order identity, invalid IDs or types, non-finite values,
an out-of-range cursor, and cursor/order disagreement. It uses no pickle,
executable deserialization, or custom object hooks. Failed restore does not
mutate another state.

The resume demonstration checkpoints with `next_step = 137`, meaning 137
calls are complete and zero-based sample index 137 is next. Its prefix contains
34 completed online epoch accumulators and a one-sample partial accumulator
for epoch 35, as defined above; no prefix VM calls are replayed after
restore. That row is `train-neg-1` with `x = -1`. An uninterrupted run and a fresh Python process
restoring that checkpoint must select the same next row and produce identical
NN58 serialized state and step outputs after one next step; the next cursor is
138 and its upcoming row is `train-pos-1` with `x = 1`. Both runs then reach
the same final state after the remaining fixed schedule. This exact comparison
is within the same pinned Python/runtime
configuration; it makes no cross-version or cross-platform floating-point
reproducibility claim. The application, not NN58's caller-supplied cursor,
checks that each actual row is selected from the declared dataset order.

The offline inference bundle contains only the admitted graph description,
the original NN58 training-model identity, and an owned data-only parameter
snapshot. In reviewed NN58 source revision
`5fe8286165694c21d048aae9c7c21fc9a97852c9`, there is no stateful inference
entry point. `run_neural_bytecode_forward(module, inputs)` is the existing
public forward API, and it rejects modules with `training_version` set. NN59
therefore keeps stateful training and frozen-parameter forward inference as
distinct operations; this contract adds no NN58 API.

Before inference, the application validates the exact original graph bytes,
compiles that admitted graph with `compile_neural_graph_to_training_bytecode`,
and restores `vm-state.json` with `restore_neural_training_state`. It requires
the restored state model ID to equal the original training module's compiler
model ID, parameter bindings in role order `(w, weight)` then `(b, bias)`, a
restored parameter map with exactly the IDs `weight` and `bias`, finite
binary64 parameter values, zero gradient buffers, and terminal cursor 400. These checks
bind the snapshot to the original graph and run metadata before projection.
The original model ID remains provenance for the training graph only; it must
never be assigned to or claimed as the identity of the projected forward
module.

The inference bridge builds a fresh graph copy with the exact admitted four
node IDs and three edge endpoints. It copies the validated input, constant,
weighted-sum and output node descriptions; creates projection-only edge IDs
`00-weight`, `01-bias`, and `02-output` in that order; sets the `x -> affine`
and `one -> affine` weights from validated parameter ID/role lookups; omits
`nn.trainable` and `nn.param` from those copied edges; and retains the
`affine -> y` unit edge. The fixed edge-ID order places the weight term before
the bias term in the existing forward compiler. The original training
snapshot stores its parameter map in sorted ID order (`bias`, `weight`), which
differs from the binding role order (`w`, `b`); the bridge must use explicit
`parameters["weight"]` and `parameters["bias"]` lookups, never zip map values
with graph edges. It does not change the original graph or training state.
The copied graph compiles through the existing
`compile_neural_graph_to_bytecode` API to an eight-instruction forward-only
`CANN` version-0 module (`training_version is None`, `model_id is None`) with
the observed opcode sequence `LOAD_CONST`, `LOAD_INPUT`, `LOAD_EDGE_WEIGHT`,
`MUL`, `LOAD_EDGE_WEIGHT`, `MUL`, `ADD`, `STORE_OUTPUT`. It is executed by
`run_neural_bytecode_forward`. The original 18-instruction training
module/model ID remain training provenance and are never relabeled as the
projected module identity. The bridge never computes `w*x+b` in host code,
deserializes bytecode, invokes the training step on validation/test rows, or
runs an optimizer.

The existing forward executor has permissive input semantics, no complete
module validator, and no NN58 finite-intermediate checks. The app accepts no
caller-supplied bytecode: it constructs the fixed projection only from the
validated graph and snapshot. It converts each schema-bounded integer input to
an exact Python `float`, verifies the value is finite, and requires the forward
module to be forward-only before VM execution. Before writing a result it
requires the output to be an exact `dict` with only key `y`, an exact Python
`float` value, and a finite score; non-finite output fails without publishing
a successful inference result. The training snapshot's serialized bytes and
values remain unchanged.
Tests instrument the actual NN58 forward function, assert projected edge
weights equal the restored parameters and original graph/state bytes remain
unchanged, and compare the VM output with an independent exact Fraction
oracle. A test-only owned state with `weight=2`, `bias=1` must return `7` for `x=3`
and `-5` for `x=-3`; for `x=3`, swapped bindings return `5`, stale zero
initialization returns `0`, and a missing bias term returns `6`. A wrong-projection-weight mutant must be
rejected by that oracle. The compiled forward `ADD` reduces a list with Python `sum`, while the training
VM uses a direct two-operand addition; score parity is checked within a fixed
local numeric tolerance, not bitwise across those routes;
this is not a universal bitwise cross-route guarantee. These checks establish
route use and numeric agreement for this fixture, not source binding or a
general inference proof. It requires only this repository's Python packages
and does not claim browser inference.

### Artifact write failure and no-overwrite behavior

Every run uses the caller-supplied `run_id` to create one new run directory
with exclusive-create semantics. If that directory already exists, the run
fails before writing and never overwrites or merges into it. The adapter
writes only the exact logical filenames listed in the run-output allowlist
below. It first writes the bounded non-receipt payload files into that new
directory, then reads the payload files back through the same scoped
capability and checks their bytes, limits, digests, and schemas.

The adapter publishes the receipt through one deterministic, exclusive
staging handle named `.nn59-private-stage-<first-16-hex-of-payload-SHA256>.tmp`
inside the already-created destination directory. It creates that exact name
with exclusive-create semantics in the pinned, exclusively controlled
destination directory. Ownership begins at that successful exclusive create:
the private adapter retains a sealed owner token and the opened directory
handle across stream close, along with the stage entry's file identity. It
writes the complete bounded receipt, closes it, reads the stage back through
the pinned directory handle and compares the bytes, then performs one
same-filesystem atomic no-replace hard-link/create operation relative to that
same pinned directory handle from the owned staging entry to
`run_receipt.json`. This atomic link is the publication linearization point:
before it succeeds, no successful receipt exists; after it succeeds, the
complete receipt is accepted. The implementation uses no random name, ambient
randomness, overwrite fallback, or rename that may replace a destination.
A foreign pre-existing stage name is a collision: it is neither opened,
overwritten, nor removed. If the backend cannot create the staging file or
perform the atomic no-replace link on the same filesystem, the CLI fails
closed without a receipt.

The staging directory entry remains private and is never a public payload,
even after the link creates a second name for the same inode. Before the link
commits, failure cleanup may discard only the unpublished private stage alias.
After the link commits, the receipt name and private stage alias share an
inode: postcommit cleanup may release only the owned private alias and must
never unlink, truncate, or otherwise mutate `run_receipt.json` or that shared
inode's contents. This owner-only alias release is the one narrowly scoped
`fs:delete` action; the capability taxonomy's delete target is limited to
this deterministic stage name under the pinned new run directory, not a
general `delete(path)` service.

The created run directory is exclusively owned by this invocation and is not
shared with concurrent untrusted writers. The pinned directory handle prevents
replacement of the parent path from redirecting publication. The adapter
records stage identity and checks it before alias release, but identity-check
then unlink is not an atomic proof against another process with the same
authority replacing the stage directory entry between those operations.
Therefore same-authority concurrent mutation is outside the namespace trust
assumption. If ownership, the pinned parent, or the entry identity is uncertain,
the adapter retains the possible orphan and emits a bounded diagnostic; it
never removes a foreign entry. Before the link commits, any write, close,
readback, digest, validation, link, or owner-confirmed cleanup failure returns
failure and no successful receipt is present; an owned stage that cannot be
discarded may remain as one private auxiliary file in the incomplete attempt.
After the link commits, cleanup of the private alias is best-effort and cannot
invalidate or remove the accepted receipt. If that cleanup fails, the command
reports the completed publication as successful and emits a bounded cleanup
diagnostic; at most one private auxiliary stage alias can remain. The ten
logical payload files remain the public artifact set, with at most this one
private auxiliary alias. Before the link, staging bytes replace the
not-yet-published receipt bytes in the aggregate budget; after the link, both
names refer to one inode, not two payload copies. Thus peak payload contents
stay within 102,400 bytes for a run, excluding filesystem metadata. A later
cleanup failure makes no power-fail durability claim.

The manifest uses the existing filesystem taxonomy with exact mode-specific
read targets, create/write targets for each allowlisted new payload name,
readback targets for those newly created payloads, create/write/readback for
the deterministic private stage name, and `fs:delete` scoped only to that
stage entry under the exclusively created destination. The final receipt or
inference result target is create-only. No overwrite, sibling access, broad
wildcard filesystem service, directory listing, or general path deletion is
granted. The taxonomy has no distinct `link` action, and current generated
capability tooling does not bind this atomic no-replace and owned-alias
operation to a generated consumer interface. Until that gap is implemented
and validated, the manifest is only a scoped taxonomy declaration and is not
evidence of a completed VER00 generated-interface or enforcement
qualification. Inference output uses the same deterministic staging,
no-replace commit, and owned-handle cleanup semantics. If the selected
backend cannot provide these operations, the CLI fails before training or
publishing inference output.

Any output create, write, close, readback, digest, validation, or publication
operation fails before the linearization point, the process returns failure
and no successful receipt/result exists. An incomplete directory is retained
as an incomplete attempt; it is never reused or overwritten. A retry must use
a different caller-supplied `run_id`.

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

The current filesystem adapter requires operating-system primitives for
directory-relative no-follow opens, bounded reads through a pinned directory,
and atomic same-directory no-replace hard-link publication. Where any required
primitive is absent, the CLI fails closed before reading inputs, executing a
training step, creating an output directory, or publishing an artifact. The
current Python adapter uses POSIX `dir_fd`, `O_DIRECTORY`, and `O_NOFOLLOW`
operations; native Windows execution of the filesystem adapter is unsupported
and is not qualified by the Windows build. Windows may still run pure lifecycle,
schema, scheduler, and evaluator tests. Those tests do not establish Windows
filesystem safety or cross-platform runtime parity. Do not replace the pinned
operations with pathname checks, check-then-open, or replace-capable rename
fallbacks to make an unsupported host appear to pass.

Darwin's `/var` and `/tmp` are platform-provided symlink aliases for
`/private/var` and `/private/tmp`. Before the pinned component walk, the adapter
may translate only those exact root prefixes to their canonical targets, and
only after `lstat` confirms the prefix is a symlink and `readlink` matches the
platform's fixed relative target (`private/var` or `private/tmp`) or its
equivalent absolute target. The descriptor walk then starts at `/` and still
opens every canonical component with `O_NOFOLLOW`; every component after the
one verified platform alias remains subject to the ordinary no-follow rule.
This narrowly accepts OS temp roots without accepting a caller-selected
symlinked directory beneath `/var` or `/tmp`. Never apply `Path.resolve`,
`realpath`, or general symlink expansion to a caller-supplied path. On other
hosts, or if either Darwin alias is missing or has an unexpected target, do not
rewrite the path. Tests must cover a synthetic Darwin alias on Linux, successful
opening of its canonical target, rejection of a symlink below that target, and
rejection of an unexpected alias target. Such simulation is not a native Darwin
filesystem result; hosted macOS CI remains required.

**Contract correction:** the preceding platform-alias paragraph was an
incorrect draft and does not authorize path normalization in the CLI. The
runtime `_open_directory` contract remains unchanged: every caller-supplied
component is opened with `O_NOFOLLOW`, including a `/var` or `/tmp` spelling.
Do not resolve a public CLI path or add a runtime exception for these aliases.
Tests that create their own trusted `TemporaryDirectory` fixture may resolve
that newly-created fixture root strictly at the test-fixture boundary, before
adding symlinks or passing derived paths to the adapter. The Linux alias
simulation must show that the raw alias path is rejected, the canonical trusted
fixture root works, and an explicitly-created symlink beneath that root is
still rejected. This test setup rule cannot be used for caller-supplied paths.

The Windows package suite still runs portable installed-plan validation,
absolute-binding checks, refusal controls, and the zero-observed-tests
rejection. Those fixtures must use paths that are absolute on the host that
constructs them; because an installed profile is pinned to Linux, the
serialized fixture then uses canonical POSIX absolute path identities. A
root-relative POSIX spelling such as `/fixture/...` is not an absolute
Windows host path and must not be used to construct the fixture.

Fresh installed-output capture requires the pinned Linux installed runtime and
POSIX native filesystem adapter. Linux runs the current-head capture path
without skips. Unsupported hosts use a hash-pinned, explicitly old-revision
capture as frozen data for pure validator mutation controls; that fixture keeps
its original source revision and is never current producer evidence. The
successful real public-CLI controller oracle runs wherever the POSIX
pinned-directory adapter is supported. Keep the portable zero-test rejection
independent of that successful native oracle, so Windows still proves that a
controller cannot admit a command that selected no tests.

The run-context JSON is supplied only as the literal bytes of one
`--context-json` CLI argument in train/resume modes. The adapter converts that
single argument to UTF-8 bytes, enforces its 4,096-byte bound, and passes those
bytes to the pure parser. There is no context file, environment fallback, or
ambient metadata lookup; paths listed inside context are identities only.

Read authority is mode-specific:

| Mode | Exact reads | Other explicit inputs |
| --- | --- | --- |
| `train` | `code/datasets/scalar-threshold-v1/rows.jsonl`; `code/programs/python/scalar-affine-vm-experiment/run-config.json`; `code/programs/python/scalar-affine-vm-experiment/graph.json` | Literal `--context-json` bytes; its `run_id` names the new output |
| `resume` | Same three inputs as `train`; exactly `runs/<source-run-id>/resume-checkpoint.json` under the caller-selected run root | Literal `--context-json` bytes with a new output `run_id`; explicit source-run ID |
| `infer` | Exactly `graph.json`, `vm-state.json`, and `inventory.json` under one selected bundle root; exactly one selected `inference-input.json` file | Literal `--expected-inventory-sha256`; no run context, dataset, config, or checkpoint |

Each mode checks byte limits before parsing. The train scheduler receives only
train rows even though the application validator has checked all 8 dataset
rows; evaluation receives held-out rows only after the fixed training state
is frozen. Resume opens only the exact checkpoint path derived from the
selected source run ID, with no directory listing or sibling read. Inference
reads and verifies all three bundle files, including the inventory and its
graph/state payloads; it does not claim to verify unread bytes. A downloaded
bundle is supplied through these same three exact logical file reads and the
expected digest from its receipt/release record; the inference process uses
no network.

Readback of newly created output payloads is separate from input authority
and is restricted to files created inside the new run root. Train/resume may
create only the ten run-output files listed above, under an exclusive new
run ID. Inference may create only one new `inference-output.json` in its
selected output root, using bounded atomic create-only publication; an existing
result path is an error. No mode has a general directory reader or unrestricted
filesystem object. Missing or overbroad bindings fail before VM execution;
the CLI must not pass a general filesystem/service container into the pure
runner. Capability declarations and tests do not establish OS sandbox
confinement.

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
- independent checks that epoch 1's four online pre-update samples have
  accuracy `3/4`, while the separate frozen state after epoch 1 has train
  accuracy `4/4`; the score-zero prediction rule is `+1`, distinct from the
  majority-baseline tie rule of `-1`;
- tests for the specified outcome, training-only baseline, fit/evaluation
  separation, exact row identity and order, zero input rejection, and
  train/validation/test disjointness;
- a saved-checkpoint fresh-process continuation test at step 137, including
  comparison of captured prefix VM returns with checkpoint accumulators, plus
  exact offline inference parity using the existing forward-only NN58 VM route,
  with captured step137/138 calls and stored-prefix accumulators checked against
  actual training-call returns;
- malformed, tampered, oversized, wrong-identity, wrong-cursor/order,
  missing/extra/reordered prefix epochs, inconsistent prefix or partial
  counts/sums, cursor-to-prefix mismatch, duplicate-row, leakage,
  altered-config, duplicate/unknown JSON field, wrong JSON numeric-token type,
  non-finite token, and every byte/count
  boundary and one-over-limit negatives for the listed formats;
- output-backend tests for disk-full/short-write/close/readback/stage-name
  collision/foreign-stage ownership/precommit link failure/postcommit cleanup
  failure, proving the linearization-point behavior, no success receipt before
  commit, no receipt deletion or false failure after commit, no stage overwrite,
  correct shared-inode alias semantics, pinned-parent/namespace assumptions,
  owner-confirmed cleanup, and no existing run overwrite;
- recording/denying capability tests for the three mode-specific read
  allowlists, literal context ingestion with no file read, exact bundle and
  inference-input reads, and rejection of sibling/extra files; readback of
  newly created output files is tested as a separate grant;
- bounded reproducible property/fuzz cases for partition, cursor-to-row
  selection, receipt/checkpoint schemas, and inference inputs, with explicit
  seeds/case budgets;
- an executable negative control that replaces the VM update with a wrong
  derivative/update and is rejected by an independent numerical oracle. This
  is test instrumentation against executable behavior, not a forged-trace
  attestation or source-binding claim;
- offline inference tests that instrument both `compile_neural_graph_to_bytecode`
  and `run_neural_bytecode_forward`; require an eight-instruction CANN version-0
  module with `training_version` and `model_id` null, restored-parameter edge
  values, and immutable training-state bytes; compare VM outputs to the
  independent Fraction oracle; require seam outputs 7/5/0/6 for
  correct/swapped/stale/missing-bias states; verify original graph/state
  immutability; and detect a wrong projected-weight mutant;
- a static assertion that the exact compiled instruction trace serializes to
  4,439 bytes under the specified local serializer, plus an 8,192-byte
  pre-publication cap check and one-over-limit rejection;
- scoped package tests, Ruff on every changed Python file after the final
  test edit, and line/branch coverage reports with source scope and uncovered
  cases stated separately;
- a package-local Warrant model of the bounded integer scheduler/partition
  projection, with selected claim samples and a faulty model control.

The bounded CWE-20 obligation applies to input validation at row/config
parsing, partition membership and row identity, scheduler/cursor mapping,
checkpoint/inference envelope restore, and logical artifact-name validation.
Negative controls exercise these boundaries. The explicit 32 KiB checkpoint
and 16 KiB inference-bundle limits are local parser resource bounds; they do
not establish CWE-400 resource-exhaustion safety or class-wide absence. Hash checks establish only
the checked bytes' digest consistency. The copied forward-graph route does not
prove source binding; it combines strict fixture/state validation, execution
through the existing forward interpreter, and independent numeric oracles.
Warrant validates only its bounded
integer model, not Python behavior, VM source binding, binary64 arithmetic,
security classes, or the actual training run. Property/fuzz budgets do not
prove all possible inputs safe. No SAT, source-proof, signature, general
framework, cross-language, or platform-wide result is implied.

## Bounded model-runner admission (follow-up #21301)

The package-local development runner admits one exact evaluator suite, not an
arbitrary nonempty or equal-sized passing collection. The expected examples,
in evaluator order, are `first_train_row`, `second_train_row`, `third_train_row`,
`fourth_train_row`, `known_negative_target`, `known_positive_target`,
`affine_integer_projection`, `score_zero_is_positive`, `cursor_position`,
`validation_partition`, `test_partition`, and `zero_is_outside_dataset`.
The seven expected claim identities are `train_fixture_targets_match_sign_rule`,
`threshold_tie_is_positive`, `affine_projection_matches_integer_arithmetic`,
`epoch_row_cursor_projection`, `train_rows_stay_in_train_partition`,
`train_rows_never_equal_validation_rows`, and
`train_rows_never_equal_test_rows`. Names, order, kinds and count are fixed;
missing, extra, duplicate, renamed, downgraded or malformed results fail closed.
A successful result requires boolean `passed: true` and matching pass verdict
status/outcome; truthy strings or contradictory/missing verdicts do not pass.
The runner always supplies seed590059 and128 claim samples to both evaluations;
these are local bounded sampling settings, not a universal theorem.

The negative control replaces exactly one complete definition of `train_target`
with the wrong-negative-target definition. An absent or repeated mutation anchor
fails before either evaluation. Both good and mutated source must parse and
evaluate normally; thrown parser/import/evaluator errors remain errors, never
credit for rejecting a semantic mutant. The mutated suite retains the same19
identities/kinds. `known_negative_target` must specifically return boolean
`passed: false` with a fail status/outcome and `example-mismatch` code. Any
other failed check cannot substitute for that independent target example;
malformed results and contradictory verdicts fail closed for either suite.
For this fixed model/seed/budget, every other mutated result must pass; an
unexpected failure is an admission error, not extra mutant credit.

The callable validation core accepts source text and only the supplied parser
and evaluator functions. It imports no host services and never builds/loads a
compiler. The existing CLI boundary reads its one model, imports the explicitly
supplied compiler entry and emits the report. Regression fixtures exercise that
actual CLI and actual evaluator through invocation-owned temporary copies;
forwarding adapters alter evaluator outputs only for declared admission controls.
The tests must prove the unmodified evaluator and admitted model pass, reject
real model removal/renaming/claim-to-example changes, pin both evaluation budgets,
and reject malformed/empty results and missing/wrong/escaped mutation witnesses.

No production application capability grant changes: this is a Node development
qualification tool, outside Python BUILD and outside the production runtime
manifest. Generation, dependency effect analysis and OS confinement for this
Node qualification boundary remain unimplemented; the host separation is not a
sandbox claim. This amendment adds no CI workflow/gate or protected CI result;
#21301 remains open for that separate adoption work. The model's integer scope
and all source/VM/binary64/SAT/CWE limitations above remain unchanged.

## Public artifact and Forme delivery stage

After the NN58 dependency is merged and the exact current code and artifact
bytes pass review, publish versioned bundle/receipt assets as a GitHub Release
with a unique source-commit-tied tag. An accepted version is never reused,
repointed, or replaced; corrections use a new version. Release assets are the
durable download surface, not Actions artifacts. Code and learned-parameter
bundle retain the repository MIT license with an explicit notice; the
synthetic dataset is CC0-1.0; Forme blog prose is CC BY-SA 4.0. Verify the
actual re-downloaded release bytes against the published receipt and inventory,
then run offline inference from those bytes. Add a static Forme blog post
using the exact authored-input registration, identity sidecar, required
deterministic assets, accessibility/mobile checks, and existing Pages
pipeline. The page links to the immutable release assets and receipt, states
the exact CPU environment, and describes unsupported claims. The post remains
static; no browser runtime is promised. No public artifact, post, or
publication is part of this specification-only stage.

### NN59-only release descriptor and acceptance (specification only)

This stage adds no implementation, workflow, producer run, upload or article.
It reuses the ten run files, `NN59-receipt-v1`, `NN59-inventory-v1` and existing
`infer` CLI; it does not introduce a registry, archive format or downloader.
The actual merged NN58 and NN59 source must first qualify, including #21301.
Reviewed local commits and dummy test contexts do not satisfy that condition.

**Version and exact assets.** Use repository `adhithyan15/coding-adventures`
and tag `nn59-affine-v1-<source_revision>-<run_id>`, with the existing full
40-hex source revision and existing bounded run ID. The tag must target that
exact admitted source commit. The release has exactly eleven flat assets:
`dataset.jsonl`, `run-config.json`, `graph.json`, `resume-checkpoint.json`,
`instruction-trace.json`, `vm-state.json`, `inventory.json`,
`inference-input.json`, `inference-output.json`, `run_receipt.json`, and
`release-descriptor.json`. No archive, path separator, symlink, private stage,
extra file or executable loader is admitted. Preserve each existing per-file
cap and the current **102,400-byte** aggregate ten-file run cap. The complete
three-file inference bundle remains at most 16,384 bytes; checkpoint and run
receipt remain at most 32,768 bytes each. The descriptor is at most 8,192 bytes;
the eleven assets together are at most 110,592 bytes. Earlier planning's
77,824-byte run cap is superseded by the current checkpoint-size contract.

`release-descriptor.json` is compact UTF-8 JSON with exactly these keys:
`format`, `source_revision`, `run_id`, `tag`, `licenses`, `assets`,
`intended_use`, `limitations`, and `producer_evidence`. Its format is
`NN59-release-v1`; source/run/tag must agree with the complete accepted receipt.
`assets` lists exactly the other ten assets in ascending name order, each an
exact `{name, bytes, sha256}` record: positive integer byte count, actual
bounded file length and 64 lowercase hex SHA-256 of the exact uploaded bytes.
The descriptor does not hash itself. A separate expected descriptor digest
from the reviewed publication job and release API binds its downloaded bytes;
replacing both content and an untrusted expected digest is not authentication.
Reuse the existing inventory's two graph/state records and receipt's inventory
and checkpoint digests; all overlapping identities must agree.

`licenses` is exactly `{code_and_bundle: "MIT", dataset: "CC0-1.0", blog:
"CC-BY-SA-4.0"}`. Release notes include these notices and links to the license
texts at the exact source revision; dataset licensing alone does not license
learned outputs. `intended_use` and `limitations` are nonempty strings of at
most 1,024 UTF-8 bytes each. State the eight-row teaching task, sign baseline,
CPU reference environment and absence of real-world/generalization claims.
`producer_evidence` is exactly `{url, sha256}`: a public, immutable evidence
record pinned to a full evidence commit in this repository, with a 64-hex
digest. That record names the actual source revision; its evidence commit is
separate, avoiding a self-referential run/commit requirement. The selected
record must be published before release creation; missing or
unverified evidence blocks publication. This is an unsigned evidence link,
not a signature, source binding or self-authenticating descriptor assertion.
Unknown/duplicate keys, wrong token types and nonfinite numbers fail closed.

**Producer and read-only preflight.** A separately reviewed qualification step
checks actual merged-source/dependency identities and the real caller context,
executes this fixed experiment and its independent oracle/resume/inference
acceptance, and records exact code/tool/data/config/receipt/artifact digests
and the named environment in that public evidence record. The caller context
remains supplied identity data, never independent attestation. A complete run
receipt must have passing task acceptance; a decreasing loss is insufficient.
The future preflight takes the accepted bounded files and explicit read-only
repository/release metadata. It has no write token. Follow the existing
`check_human_language_book_publication.py` separation and collision rules;
reuse its design, not its PDF-specific asset contract.

An absent release permits creation only when the tag is also absent. An
existing tag without its release, wrong source/tag target, missing/extra/
duplicate assets, size/digest mismatch, draft/prerelease state or unconfirmed
`immutable: true` blocks publication. An identical published immutable release
is a verified no-op. Never delete/overwrite assets, retarget a tag or repair a
collision in place; corrections require a fresh accepted run/version. Retain
accepted versions without scheduled expiry. GitHub administration can still
remove them; this retention policy is not a permanence guarantee.

**Write boundary and independent acquisition.** Only a separate least-authority
publisher may create the reviewed release/tag and upload the exact accepted
assets. Grant only the repository-scoped `contents: write` permission needed
by GitHub; it is broader than release-only authority. The reviewed publisher
binding admits only the selected tag/release/asset calls and runs no checkout
or repository-controlled code; this manual boundary is not an OS sandbox.
Authenticate and re-read
the real release state/assets after publishing before reporting success.
Then a separate read-only acquisition step, without a write token, downloads
all eleven actual public assets from that selected release into a new owned
bounded directory. Do not reuse producer files, Actions artifacts or cached
bytes as the round trip. Enforce exact names/caps before parsing, check the
API and independently supplied descriptor digest and every asset digest, and
validate receipt/inventory cross-links. No arbitrary URL/redirect host,
archive extraction, executable deserialization or package installation from
an artifact is admitted; implementation must specify its narrow HTTP binding.

A fresh process uses the existing offline `infer` command with downloaded
graph/state/inventory, downloaded input and the accepted inventory digest.
Compare exact result row IDs/order/predictions and finite scores within the
existing 1e-12 scoped tolerance against downloaded accepted output. Retain
actual missing/altered bytes, wrong expected digest, collision/replay and
failed-inference controls before implementation; setup errors are not faulty
model rejection. Public bytes passing this check do not prove provenance,
all inputs, source equivalence, SAT or general CWE absence.

**Forme follow-on.** Only after that public round trip, add the static post,
persisted-identity sidecar and exact authored-input registration/projections
under the existing blog/Pages route. Include primary historical context,
commands, sign baseline, actual results/failures, release/evidence links and
unsupported claims. Qualify deterministic assets, existing route checks and
PF02a accessibility/mobile behavior. No browser inference, Mac measurement or
completed publication is implied by this specification.

### First offline descriptor helper slice

Implement only pure `release_descriptor.py` construction/strict validation of
this descriptor against an exact dict of the ten logical names to immutable
bytes. Public APIs are `build_release_descriptor(files, *, source_revision,
run_id, intended_use, limitations, evidence_url, evidence_sha256) -> bytes`
and `validate_release_descriptor(raw, files) -> None`. Neither mutates inputs
nor reads paths, discovers sources, executes a model or acquires host services.
Reject unknown/missing names, non-bytes/empty/oversized payloads before hashing.
Check exact dict type and cardinality ten before constructing any input-sized
collection/copy or iterating keys. Rejecting a hostile oversized mapping only
after copying its keys violates this admission bound. A public-API regression
preallocates a 50,000-key caller map outside measurement; helper-only traced
peak allocation must remain below 262,144 bytes on rejection. This coarse
budget excludes caller-owned input memory and is not a total process-memory
or universal allocator/platform guarantee.
The descriptor uses the ordered keys above, sorted asset records and existing
compact ASCII JSON encoding. Reject duplicate/unknown keys, noncanonical
encoding, nonfinite/floating byte counts, bool-as-int, wrong counts/types,
invalid UTF-8, nesting beyond six levels and oversize bytes before decoding.
Evidence URL must be `https://github.com/adhithyan15/coding-adventures/blob/`
plus a full lowercase40-hex evidence commit and a nonempty plain relative
ASCII path of at most128 bytes without empty/dot/dotdot segments or query/
fragment/escapes. Its commit need not equal source; no network/evidence read
or authentication occurs in this slice. Text fields retain the1024-byte cap.

Check the receipt's format/status/run/context source identity and passing
acceptance, checkpoint digest and inventory digest. Check inventory's exact
two graph/state records against supplied bytes and descriptor assets. These
are overlapping identity/projection checks, not full receipt/metric/graph/
checkpoint validation or producer qualification; opaque payload contents can
still be invalid. Existing complete acceptance remains mandatory upstream.
No filesystem object is accepted: symlink/TOCTOU/ownership confinement remains
the later host boundary's obligation, while CWE-22-style hostile logical names
are rejected here. CWE-20 is tested for this byte/schema boundary; size/depth
caps address bounded CWE-400 inputs without proving resource-class absence.
Add a companion package-local Warrant integer size/count projection, separate
from the existing exact19 suite; Python/source binding and SAT remain incomplete
unless independently executed evidence discharges them. Preserve actual RED,
independent expected descriptor bytes/hash, malformed/overlap controls, bounded
seeded properties/fuzz and scoped branch coverage. This slice does not complete
HTTP/API preflight, actual merged-source run, publication/re-download or Forme.

### Separate release projection execution and admission

The companion now receives a separate pure injected admission helper and CLI
with one explicit compiler entry argument. Preserve the primary nineteen-result
suite/runner unchanged. The new ordered four-result contract is exactly
`exact_ten_assets`/example, `oversized_descriptor_rejected`/example,
`admitted_descriptor_is_bounded`/claim, `admitted_total_is_bounded`/claim.
Evaluate the actual source with seed590060 and128 claim samples; any missing,
extra, duplicate, renamed, kind-changed, failed, nonfinite or malformed result
is an admission error. Pin boolean verdicts and outcome/status agreement.

Two actual-source controls must parse/evaluate normally. Mutate the unique
complete assets model from count==10 to count==11; require the named
`exact_ten_assets` example-mismatch. Separately mutate the unique complete
descriptor model upper bound8192 to8193; require the named
`oversized_descriptor_rejected` example-mismatch. Missing/repeated/unapplied
anchors, wrong failed names and parser/import/evaluator errors cannot count as
successful semantic controls. For the verified readonly d471 compiler and
fixed seed590060/128 profile, each named example is the sole observed mutant
failure; admission requires every other result to pass. The upper8193 mutant
also mathematically falsifies the descriptor-bound claim at8193: sampled pass
is not universal discharge. Compiler/sampler/seed changes can fail closed and
require new qualification/admission review. Observe exact options through actual evaluator
forwarding tests, not a fabricated all-green result oracle.

Qualify the current source and trusted readonly compiler artifact against its
recorded source/export/build inventory. Reuse unchanged compiler18 evidence by
verified identity without calling it a new run. Independently evaluate a
finite model boundary grid around asset count10, descriptor0/1/8192/8193 and
run0/1/102400/102401, including negative values, in private source-identified
fixtures outside the admitted four suite. Add actual CLI/admission weakening,
property/fuzz and scoped pure-helper coverage. None of this binds Warrant to
Python, proves SAT/typecheck/all integers/resource allocation/CWE absence or
implements CI, actual producer qualification or publication. Development CLI
host bindings/effect analysis remain manual and unconfined.

### Local release-state capsule classifier

The next pure slice is `release_state.classify_local_release_state(descriptor_raw,
run_files, state_raw) -> "create" | "noop"`, raising `ContractError` otherwise.
This classifies caller-supplied local metadata only: neither decision grants
publication authority or proves producer/source/authenticated GitHub state.
Reuse `validate_release_descriptor` and the existing short-string JSON parser;
no filesystem, HTTP, token, clock, environment or process interface is added.

Require exact bytes types and descriptor/state bounds8192 before parser/hash
work; exact dict/ten-file cardinality before input-sized copies. After bounded
JSON parsing, require asset-list cardinality11 before iterating/copying keys or
constructing sets. Reuse existing descriptor/per-file/aggregate bounds. The
state capsule is at most8192 compact ordered ASCII JSON bytes, no duplicate or
unknown keys, nonfinite numbers, bool-as-int sizes or nesting beyond six. The
existing parser's128-byte string limit fits every capsule field; it must not
be used to parse the descriptor's1024-byte prose. No input mutation is allowed.

Capsule keys are exactly `format`, `repository`, `tag_target`, `release` in
that order. Format is `NN59-release-state-v1`; repository is exactly
`adhithyan15/coding-adventures`. Tag target is null or a full40-lowercase-hex
commit SHA, already peeled by a future adapter. Release is null or an exact
ordered object `tag_name`, `target_commitish`, `immutable`, `draft`,
`prerelease`, `assets`. Source/tag must equal the admitted descriptor; commitish
must be the full source SHA, never a branch. All three flags are exact booleans;
existing releases require `true`, `false`, `false` respectively. Missing/null/
unconfirmed values never default to a safe state.

Assets are exactly11 records in arbitrary order, each with exact ordered keys
`name`, `state`, `size`, `digest`. Names are the ten admitted run assets plus
`release-descriptor.json`, with no duplicates/extra/path forms. State must be
`uploaded`; size is a positive integer token equal to the accepted byte length,
not bool/float; digest is `sha256:` plus the exact64-lowercase-hex byte digest.
Include the descriptor's own length/digest. First validate the descriptor and
its cross-links, then compare metadata against those accepted immutable bytes.

Absent release and absent tag classify as `create`; absent release with any
tag is a collision. Existing release requires the exact source tag target,
exact tag/commitish, confirmed immutable/published flags and all11 exact assets
for `noop`. Every other case rejects: never overwrite/retarget/delete, infer
missing server fields or repair a collision. Metadata can be forged or stale;
real API pagination/404/authentication/transport/snapshot truth is future work.
No source qualification, signed provenance, upload or re-download is implied.

Retain public-API RED before code, independent create/noop truth tables, all11
asset-position corruption, shuffled-order invariance, seeded fuzz, no-mutation,
coarse rejection-allocation and scoped branch-coverage evidence. CWE-20/22/400
here cover local schema/logical-name/cap rejection only; no filesystem or
class-wide safety proof. Existing19/4 Warrant suites remain unchanged; a
release-state model/source/SAT obligation remains separately incomplete.

### Bounded read-only metadata adapter

Implement only `read_release_state_capsule(tag, *, get, now) -> bytes`, with
explicit caller capabilities `get(relative_path, *, max_bytes,
timeout_seconds) -> (status, body_bytes)` and monotonic `now() -> seconds`.
These callbacks are not hostile-Python isolation. The core imports no network,
clock or filesystem service. `release_read_http.anonymous_github_get` is the
separate fixed anonymous HTTPS application binding; no arbitrary host, method,
headers, token, cookies, netrc or ambient proxy is admitted. TLS certificate/
hostname verification remains enabled; reject every redirect and TLS downgrade.

Validate the exact NN59 tag grammar before requests. Fixed repo paths are only
release-by-tag, tag ref, at most four annotated-tag objects by40-hex SHA, and
release-assets by positive non-bool integer ID at most2**53-1 with literal
`per_page=100&page=1` or2. Never follow URLs supplied by server JSON. Use fixed
GitHub JSON Accept/APIversion2022-11-28/UserAgent headers and the public
`https://api.github.com` origin. No write/payload/settings endpoints are allowed.

Cap at16GETs,65536 body bytes per response and1048576 aggregate body bytes;
read at most limit+one and reject oversize before decoding. Before each request
check the injected monotonic clock, no more than30 observed seconds total,
and supply timeout at most3 seconds/remaining budget. Recheck after requests;
zero automatic retries. These are body/JSON and cooperative observed-time
bounds, NOT total transport/TLS/header/DNS allocations or a universal hard
wallclock/liveness guarantee. DNS and stalled/blocking stdlib reads can exceed
expectations; hard interruption, header/TLS memory and live backend liveness
remain explicitly unqualified. The HTTP binding rejects oversized declared
Content-Length and response bodies but does not claim total transport memory.

Decode bounded raw GitHub UTF-8 JSON with duplicate rejection, nesting at most
eight, finite numbers and numeric-token length at most24. This upstream parser
is distinct from the capsule's128-byte-string parser; irrelevant bounded JSON
fields are ignored only after decoding. Validate projected field types before
request construction/collections. Only release-by-tag/tag-ref404 with a valid
JSON `message: "Not Found"` may mean public-view absence. A malformed404 or any
other404, denied/rate-limited/5xx/unknown status, parse/transport/timeout error
fails closed; absence is not inferred from an error. Anonymous public-view404
cannot rule out hidden drafts and is never permission to publish.

For an existing release, require full source/tag agreement and actual boolean
immutable/published flags, then dedicated assets page1 exactly11 and page2 empty.
Embedded asset arrays are not authoritative. Validate every dedicated record,
including starter/null/extra fields as observed: reject unconfirmed states,
missing/null digest or extra/duplicate names, never filter them into success.
Project only the existing exact capsule fields, sorted by asset name; size
must be positive non-bool integer, digest canonical SHA-256. The existing
classifier still owns comparison to admitted descriptor/run bytes.

Read two complete fences (release, peeled tag, dedicated asset pages). Require
matching release ID, source/tag/flags, peeled target and normalized complete
asset tuples; repeat absence too. Reject drift without retry. Equality of two
reads is NOT atomic/CAS/linearizability or protection against ABA. The retained
17-vs23 observations prove neither their cause nor a snapshot; this protocol
only refuses inconsistent observations and never invents service capability.

Retain missing-public-API RED before code, independent endpoint transcripts,
404/error/deadline/call/body/depth/tag-cycle/page/drift controls, finite
property/fuzz and scoped coverage. Binding tests use fake openers, not network.
No current live backend or immutable-target qualification is claimed. Existing
classifier, descriptor, primary19/new4 Warrant/runtime/BUILD stay unchanged.
CWE-20/22/400 checks are bounded protocol/path/resource tests, not general CWE,
source/SAT/OS-confinement proof. Actual producer, authenticated service truth,
publisher, payload re-download, Forme and CI remain separate incomplete gates.

### Capability-adopter dependency

[#21360](https://github.com/adhithyan15/coding-adventures/issues/21360) and
[NN59a](NN59a-release-read-capability-adopter.md) specify the consumer identity,
effect closure and future denial obligations. Live binding remains blocked;
this spec-only contract grants no net/DNS/time authority or runtime pass.

### Offline producer qualification/export slice

[#21367](https://github.com/adhithyan15/coding-adventures/issues/21367) and
[NN59b](NN59b-offline-producer-qualification.md) specify orchestration of the
existing producer/oracles and exact eleven-file export. This remains spec-only;
local development and optional HTTP adoption are separate from actual merged
producer/publication qualification. No trainer or twelfth asset is added.

## Non-goals and limits

This contract does not add a general experiment framework, multiple tasks,
architectures, datasets, optimizers, frameworks, languages, backends,
accelerators, external/real-world data, interactive web training/inference,
or a new virtual machine. It makes no Mac/Metal/CUDA, distributed, real-world
generalization, cross-platform float identity, signed provenance, source
proof, or broad CWE claim. Historical threshold logic remains context; this
small ADALINE-style experiment is an engineering lifecycle example, not a
claim about the first stage of the broader learning journey.


## Additive CI adoption: primary nineteen and release companion four

Issue [#21301](https://github.com/adhithyan15/coding-adventures/issues/21301)
adopts the two existing suites in the existing
`torch-embedding-warrant-model` registry gate, detect output and required job.
This local composition is not actual merged-foundation/protected-CI producer
qualification. The existing job key, plan/head guards, read-only permissions,
Node22.23.5, one locked compiler install/build/test and always-required roll-up
remain unchanged. Preserve Torch, Norm and NN58 named commands and canonical
compiler environments. Add no job, Python bootstrap or generic YAML engine.

The exact model inputs are the two Warrant files and six MJS files below the
program: `scalar-affine-vm-experiment.warrant`, `release-descriptor.warrant`,
`tests/validate_warrant.mjs`, `tests/warrant_admission.mjs`,
`tests/test_warrant_admission.mjs`, `tests/validate_release_warrant.mjs`,
`tests/release_warrant_admission.mjs`, `tests/test_release_warrant_admission.mjs`.
Also select this specification, new NN59 CI guard/catalogue/Go regression and
all actually imported registry/workflow/portfolio/metadata/compiler inputs.
The compiler package remains an affected-package dependency with its actual
locked source/test/config closure, shared tsconfig and existing compiler fixtures.
Ordinary Python, configuration, graph, dataset and producer-observation bytes
are not these abstract-model evaluator inputs and must not be advertised as
model source binding. Functional BUILD retains its separate responsibility.

Append four unique, unconditional, unsuppressed plain Node steps, in this order:

| Step | Command, run from `code/programs/python/scalar-affine-vm-experiment` |
| --- | --- |
| Validate NN59 lifecycle Warrant model | `node tests/validate_warrant.mjs "<compiler>"` |
| Test NN59 lifecycle model admission | `node --experimental-test-coverage --test-coverage-include='**/tests/warrant_admission.mjs' tests/test_warrant_admission.mjs "<compiler>"` |
| Validate NN59 release descriptor Warrant model | `node tests/validate_release_warrant.mjs "<compiler>"` |
| Test NN59 release model admission | `node --experimental-test-coverage --test-coverage-include='**/tests/release_warrant_admission.mjs' tests/test_release_warrant_admission.mjs "<compiler>"` |

`<compiler>` is exactly `${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js`,
not a private toolchain, ambient cache or different checkout. These steps have
no environment overrides. Keep primary19 (12examples/7claims, seed590059) and
release4 (2examples/2claims, seed590060) distinct, each128 samples; retain their
existing strict identity/kind/admission and named actual-source semantic mutants.
Parser/import/setup failures never qualify mutant rejection. The four-result
integer-size companion does not model release-state, HTTP or producer logic.

Register a stdlib NN59 CI guard in the production metadata catalogue and pin its
literal entry/command independently in the already-required portfolio suite.
Preserve reciprocal portfolio/metadata activation checks. Actual missing entry
or redirect to a valid other check must fail the independent active route,
without restoring or manually invoking a disabled NN59 checker. Observe missing,
duplicate, renamed, conditional, masked, wrong-cwd/compiler/environment payloads
through the real workflow observer; this is its reviewed finite scalar profile,
not general YAML/shell proof. Execute actual selected command exit propagation
and existing real detect/head/selected/unselected roll-up oracles. Exercise each
input, actual Git deletion/rename, forced/unknown affected inputs and negative
suffix/unrelated paths through the production Go selector. Preserve all prior
selectors and job interfaces. Record new bounded fault/property/coverage evidence,
exact dependency/remapped ranges and independent exact-head review before any
public promotion. This does not discharge Python/VM/binary64/source/SAT/typecheck,
all-input/general-CWE, empirical/hardware, producer/E/publication/Forme obligations.


## Explicit local dependency bindings (NN59 inherited metadata repair)

The three existing project requirements remain ordinary distribution names.
The source-checkout manifest must redirect each through `[tool.uv.sources]`
to its actual tracked sibling project: `../../../packages/python/` followed
by `neural-graph-vm`, `neural-network`, or `multi-directed-graph`. Each path
must resolve inside this repository to the matching declared `project.name`;
all three bindings are editable local sources. No dependency name/version,
allowlist, central constraint, policy exemption, or runtime algorithm changes.

The production Python runtime dependency policy is the acceptance oracle with
its complete tracked manifest collector and actual main baseline. Pin-policy
classification alone is insufficient: that classifier intentionally ignores
first-party names while runtime policy requires explicit local sourcing.
Retain the actual missing-binding failure before the manifest fix, then show
the real production target accepts the bound manifest. Removing the graph-VM
binding must restore the same refused runtime edge. Independent manifest
checks reject missing, wrong-target and outside-repository bindings; policy
alias support is not an assertion that arbitrary tracked targets are correct
for this application. Preserve policy and allowlist bytes.

This repair does not attest package installation, wheel resolution, source
execution, producer/E/public qualification, capabilities, SAT or general CWE
absence. Source revision labels for fresh affected checks name the new exact
commit. Existing source-file digests exclude pyproject metadata and unchanged
name/version package inventories remain byte-equivalent; disclose this scope
instead of relabeling old receipts as fresh new-revision executions.
