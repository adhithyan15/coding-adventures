# NN — bounded native CPU sensor-gap comparison

## Purpose and boundary

This child of #23778 runs a fixed, small synthetic comparison using the
existing `neural_framework.DenseNetwork` implementation. It is an in-memory
execution and correctness fixture. It does not establish real-building
quality, field readiness, novelty, or a release result. The reusable package
has no filesystem, network, clock, process, random-source, or global-state
access and declares zero host capabilities.

The public `sensor_gap_comparison.run_panel` core requires four explicit
collaborators: a task loader, a projector, a native candidate factory, and a
scorer. It has no default service container or implicit collaborator. A
separate pure assembly module binds the repository task, baseline projector,
native `DenseNetwork` factory, and scorer for the fixed panel. A future host
adapter remains outside this package.

## Fixed panel manifest

`PanelManifest` is immutable, schema version 1, and pins the synthetic
generator version, preprocessing version, ordered fixture identities,
candidate definitions, row order, gap list, learning schedule, and cost cap.
The task loader returns exactly five validated `Fixture` records in manifest
order. For `i` in 0…4, series `p0i` uses seed `101+i`, 192 rows, temperature
offsets `(100*i,)*9` millicelsius, humidity offsets `(-200*i,)*9`
millipercent, no heat pulses, and a T4 plus RH_4 dropout at steps 82 and 83.
Noise is zero for p00 and 30 millicelsius for the other series; the
temperature-dependent outage threshold is `None`. The report records every
returned `Fixture.source_id`; this caller data identity is a claim and is not
Git or external provenance attestation.

The existing task splitter assigns sorted series p00–p02 to train, p03 to
validation, and p04 to test. All five seed values and full building vectors
are distinct. Each series contributes the same three full gaps: `(36,3)`,
`(84,12)`, and `(144,36)`. Their anchors are steps 35, 81, and 143. The
second gap must use anchor 81 because T4 and RH_4 are unavailable at 82–83.
Each source assignment has its 36-step purge, and every anchor, context, and
gap stays within one whole-series assignment. The panel has 153 train labels,
51 validation labels, and 51 test labels.

`PanelManifest` pins the eight existing projected feature names and order,
training-only population scaling, and residual target `T4 - preceding_T4`.
The projector receives an input copy with all targets replaced by `None` and
all `label_available` flags false. It receives no fixture truth, latent
factors, outage schedule, hidden target, future endpoint, or simulator
parameters. The real labels remain in a separate scoring path. Fit one scaler
from the nine train gaps only (153 non-abstaining rows); transform validation
and test with that frozen scaler.

## Public API and collaborator boundaries

`run_panel(manifest, *, task_loader, projector, candidate_factory, scorer)`
validates the manifest and collaborator outputs before work. Collaborators are
narrow callable protocols:

- `task_loader(manifest)` returns the ordered tuple of five task fixtures.
- `projector.project_gap(example, series_id, gap_start_step, assignment,
  anchor)` returns the existing raw `ProjectedGap`; `projector.fit_scaler`
  receives train-only gaps and `projector.transform` applies the returned
  scaler.
- `candidate_factory.create(candidate_spec, seed)` returns the native
  trainable interface backed by `DenseNetwork`; no alternate runtime is
  accepted by the native assembly.
- `scorer.score(score_input)` receives immutable `ScoreInput(split, family,
  seeds, paired_keys, absolute_errors)` and returns finite MAE and nearest-rank
  p95. `split` is explicitly `validation` or `test`; keys are ordered
  `(series_id, gap_start, offset)` triples, expanded seed-major first and
  canonical-row-order within each seed. For seeds `(7,17,27)` and 51 base
  keys, `paired_keys` and the corresponding errors contain three contiguous
  51-entry blocks. Simple-rule errors repeat identically across those same
  seed blocks. For
  `n` errors, p95 is the sorted element at one-based rank `ceil(0.95*n)`, with
  no interpolation. A reversed-test scorer can change test scores by semantic
  split without relying on call count.

The fixed public records are `SeriesPlan(config)`, `GapPlan(start_step,
gap_steps, anchor_step)`, `CandidatePlan(backend, name, widths, activations,
parameter_count, seeds)`, and immutable `PanelManifest(version,
source_identity, generator_version, preprocessing_identity, series, gaps,
candidates, learning_rate, updates, batch_size, max_matrix_macs)`. A series
plan wraps the exact one-series `sensor_gap_task.GeneratorConfig`; role
assignment is produced by the task's whole-series splitter, not supplied by a
caller label. `CandidateAttempt` records candidate name, seed, status,
completed and attempted updates, matrix-MAC lower/upper bounds, numeric
parameter payload bytes, captured checkpoint slots, a failed checkpoint step
if any, and explicit unreached checkpoint steps. Each immutable
`CheckpointSlot(step, document_json, sha256, parity)` contains only canonical
UTF-8 JSON `bytes`, its lowercase SHA-256 digest, and `pass` or `drift` parity.
Bytes come from `json.dumps(document, sort_keys=True, separators=(",",":"),
allow_nan=False)`; `len(document_json)` is the byte count. The mutable
dictionary is not retained. For a failure before step 0, no slots are captured
and unreached steps are `(0,128,256)`. A failure after step 0 and before 128
keeps slot 0 and lists `(128,256)`. A drifted slot keeps its bytes with
`parity="drift"`; never encode an unreached size as zero.
`PanelReport` contains all attempt rows,
simple-rule and linear-candidate validation scores, eligible pooled stronger
network validation scores, locked family names, test scores only for locked
families, checkpoint parity, and the train-fitted scaler with ordered source
IDs. It copies `manifest_version`, `source_identity`, `generator_version`,
and `preprocessing_identity` from the manifest. Those identities and fixture
source IDs are caller/simulator claims, not Git or external provenance
attestation. The simple pool is carry-forward, neighbor-change, and the 9-parameter
linear family. Linear is eligible only if all three seeds succeed on identical
paired keys. The stronger pool is the 41- and 81-parameter families, with the
same all-three-seeds eligibility rule. These records are immutable tuples and
finite numeric data; they contain no training trace. `PanelReport` records
the scaler's 128-byte numeric payload separately. The
native public `create_native_candidate(candidate_plan, seed)` factory supports
only the three listed plans and uses `DenseNetwork.seeded`. The public
`score_errors(score_input)` provides the fixed MAE/nearest-rank rule and can
be injected as the scorer; `run_panel` still requires a scorer argument.
The narrow public `train_candidate(candidate_plan, seed, scaled_rows,
residual_targets, *, candidate_factory)` runs one fixed native seed schedule
and returns its `CandidateAttempt`; `run_panel` uses this same operation.
`scaled_rows` and `residual_targets` are immutable aligned tuples of 153 rows
and finite scalars. This operation makes the training schedule and
label-to-feature association directly testable without introducing another
general trainer or retaining history.

The task splitter may inspect every fixture, including held-out labels, to
validate canonical generator consistency and whole-series identity. After
that validation, held-out labels remain separate: none enter projection,
scaler fitting, model fitting, or family selection. Test labels are scored
only after the validation lock is complete.

Immutable report records keep manifest and fixture identities, fitted scaler,
simple-rule results, every candidate attempt, failure status and partial-cost
bounds, validation family selection, selected-family test metrics, and
checkpoint parity results. Validation selection is fixed before test scoring.
Malformed/unknown manifest identities, bool-as-number fields, wrong fixture
order, unsupported backend/architecture, and insufficient or excessive budget
are rejected before candidate creation or training. A runtime failure is kept
as a failed attempt; it is not silently dropped or retried with a different
seed.

## Rules and native training

Keep both simple rules: carry-forward and observed-neighbor-change. Score their
validation predictions on the same validation keys used by networks. For
comparison with a candidate family, repeat each simple prediction across the
three model seed keys; this leaves simple-rule MAE unchanged. For every
network family, including linear, all seeds 7, 17, and 27 must succeed and
emit the exact same ordered paired keys. If one seed fails, retain its failure
and cost bounds and mark that family ineligible. Do not remove an inconvenient
seed or row.

The three and only three native candidates are:

| Candidate | Widths | Activations | Parameters | Seeds |
| --- | --- | --- | ---: | --- |
| linear | `[8,1]` | `linear` | 9 | 7, 17, 27 |
| tanh4 | `[8,4,1]` | `tanh,linear` | 41 | 7, 17, 27 |
| tanh8 | `[8,8,1]` | `tanh,linear` | 81 | 7, 17, 27 |

Use `DenseNetwork.seeded(widths, activations, seed)`, learning rate 0.01,
256 updates, and batch size 32. For update `k` in 0…255 and batch position
`j` in 0…31, use train row `(32*k+j) mod 153`. The row order is fixed by
series id, gap start, then within-gap offset. A training step applies residual
targets; output reconstruction adds the raw preceding T4 back to the predicted
residual. Do not call `DenseNetwork.fit`, because this schedule is cyclic
minibatch training and `fit` returns a loss history. Discard every
`train_step` GradientTrace immediately; retain no gradients, losses,
activations, or weight histories.

Reject unsupported backend, architecture, update count, batch count, or budget
before creating a candidate. Each successful run records its exact training
matrix multiply-accumulate count, excluding bias/pointwise arithmetic,
evaluation and checkpoint replay. `DenseNetwork.train_step` includes the
pre-update gradient pass and its candidate-finiteness gradient pass. The
successful-run per-seed counts are 262,144 / 1,245,184 / 2,490,368 for the
9 / 41 / 81 parameter candidates. The shared per-run cap is 2,490,368 MACs.
Keep attempted and successful update counts. If a run fails during an update,
record a lower bound for completed updates and upper bound including the
currently attempted update; do not call that partial work an exact successful
cost. The successful full matrix across all nine candidate seeds totals
11,993,088 MACs. Equal update and example budgets do not imply equal compute.

Select the strongest simple family and the eligible network family by pooled
validation MAE on identical keys. Network family MAE pools its three seed
predictions and all validation keys. Break exact ties by fewer parameters,
then candidate name. Freeze this choice before scoring test. Score both simple
rules and all attempts for validation; test metrics are required only for the
selected simple family and selected network family, if one is eligible. Keep
every candidate failure row in the result. Select the strongest simple family
from carry-forward, neighbor-change, and an eligible linear family; select
the stronger network family from eligible tanh4 and tanh8.

When pooled validation scores tie exactly, sort by parameter count, then by
candidate name using ASCII byte order. Thus an all-equal scorer locks
carry-forward from the zero-parameter simple rules and tanh4 from the stronger
network family. Test scores, including reversed test scores, cannot affect
these locks.

## Checkpoints and payload accounting

For each candidate run, retain data-only checkpoints at training steps 0, 128,
and 256, and no other training state. Each checkpoint passes through an
in-memory `json.dumps`/`json.loads` round-trip and
`DenseNetwork.from_checkpoint`; replayed predictions must match the original
for the fixed probe rows within absolute tolerance 1e-12 and relative
tolerance zero. Drift is a recorded candidate failure, not a silently
replaced checkpoint. The compact parameter payload sizes count only float64
weights and biases: 72, 328, and 648 bytes for the three candidates. The
eight-feature scaler has 16 float64 values, or 128 bytes. Also report the
actual canonical JSON byte length for each retained checkpoint. Object size,
runtime, clock, and RSS are explicitly `NOT_MEASURED` by this pure core, never
zero; host telemetry is a separate open adapter task. These payload figures
are not an RSS or compact-trace claim.

## Paired UCI error contrasts

Each paired contrast is candidate absolute error minus simple-rule absolute
error on the same aligned key and label:
`abs(candidate_prediction - target) - abs(simple_prediction - target)`. This
formula applies to the overall mean, each declared horizon, every reported
block, and the minimum/maximum range across block means. Negative values mean
the candidate has lower error. Prediction differences are not paired error
contrasts.

## Independent verification oracles

The first p00 gap has raw feature
`(18.744,1,0.157,-0.079,0.157,0.157,-0.079,0)`, labels
`(18.901,19.059,19.219)`, and residuals `(0.157,0.315,0.475)`.
Independent expected MAE is `0.31566666666666665` for carry-forward and zero
for the neighbor rule, with tolerance 1e-12. For each series the 51 elapsed
steps total 774 and their squares total 17,230, so the training elapsed-step
mean is `774/51` and population variance is
`17230/51 - (774/51)**2`.

A zero-input, 32-row, eight-input linear candidate from an arbitrary seeded
weight stream (zero initial biases), with target 0.5 and learning rate 0.01
has old prediction 0, MSE 0.25, bias gradient -1, zero weight gradients, and
prediction 0.01 after one native update. This
checks wiring to the existing trainer rather than a second implementation of
training math. For nineteen zero errors and one error of 20, MAE is 1 and
nearest-rank p95 is zero.

Negative controls cover train-only scaling and label-scrubbed projection;
masked/future perturbations with unchanged feature prefixes; shuffled training
residual association with the same residual multiset; unsupported
backend/budget refusal before factory work; all-seed/same-key eligibility;
validation tie-break and a reversed test scorer that cannot change the locked
family; malformed manifest and wrong fixture order refusal before factory
creation; repeated-run determinism; and checkpoint JSON drift. A linear
candidate failing on attempted update 5 after four successful updates records
`completed_updates=4`, `attempted_updates=5`, lower MAC bound 4096 and upper
bound 5120. Step 0 remains captured; steps 128 and 256 are explicitly
unreached. The shuffled
training control checks changed associations and unchanged multiset, not a
claim that this one fixed panel must have worse MAE. Fake collaborators are
fresh test-owned objects, never monkey-patched imported or global state.

The panel has no real-data, empirical-quality, novelty, HF, host-telemetry,
4096-trace-memory, or source-authentication claim. Host CLI, cold/warm latency,
RSS, real-data evaluation, release consumers, Warrant/CWE qualification, and
unrun platform/proof gates remain open outside this core.

## Build portability

The program's BUILD front must keep its existing Linux recipe and provide a
Windows `BUILD_windows` recipe that installs the same development tools and
runs the same pytest coverage threshold and Ruff checks. The Windows recipe
uses `cmd.exe` syntax, the venv's `Scripts\\python.exe`, and relative source
paths; it does not assume a prepared environment or a repository-specific
absolute interpreter path. This is build-front parity only and does not change
runtime behavior, checkpoints, or the panel contract.
