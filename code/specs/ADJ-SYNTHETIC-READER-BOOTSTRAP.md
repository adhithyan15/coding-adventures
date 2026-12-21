# Synthetic bootstrap for the local medical reader

The user explicitly requests assistant-authored messy medical notes and their
intended interpretations, followed by actual compact-model training before
physician involvement. This new opt-in training source does not retroactively
change the eligibility of historical test-only fixtures or bypass clinical
review/export gates. It is synthetic supervision, not clinically validated gold.

## Contract and scope

Add a separate `synthetic_reader` application beside the unchanged pointer
reader. Reuse its seven factorized attribute heads, byte BIO pointer, bounded
numeric checkpoint format, NumPy inference and ADJ boundary. Do not modify the
parent medical runtime, pinned native binaries or existing teacher ledger.

Author a bounded medical concept/alias catalog and explicit realization
families. Structured states select subject, predicate/value, assertion kind,
polarity, certainty and time before rendering. Render each clause together
with exact original UTF-8 byte boundaries. Combine clauses without changing
their meanings, preserve source/family ancestry and reject duplicate/conflicting
text labels. Unknown source text must remain uncovered at inference.

Support the current contract: facts (affirmed/denied), possible affirmative
findings and questions, explicit patient/family subject, current/historical
time, medication plans and unspecified question time. Questions about medication
do not assert use or a particular clinical purpose. Do not silently lower
conditionals, overlapping attributes or ambiguous bare medication mentions into
facts. The earlier 32-example richer candidate bank is preserved separately.

## Dataset and split protocol

Use an explicit assistant-authored provenance tier and a positive opt-in flag
for training. Expose deterministic seeds/counts and bounded context. Save actual
JSONL training/dev/test data, source catalog, manifest hashes and realized row
counts. Split realization families before composition; a clause family never
crosses splits. Audit exact normalized source and composition text collisions,
and disclose that grammar components/aliases are shared. The evaluation tests
synthetic held-out realization families, not clinical or arbitrary-text accuracy.

Freeze dev/test files before training. Build the label schema from training
only. Hyperparameters and abstention policy may use dev; test is evaluated at
the recorded choice, with every prediction retained. Preserve failed runs.

## Training, deployment and evidence

Run actual local CPU gradient updates, starting from a recorded initialization.
Save immutable periodic checkpoints, final bounded numeric model, data/code
hashes, batch identity, loss/resource/runtime measurements and all evaluations.
Do not call a trained model clinically validated or general merely because
synthetic held-out performance improves. Compare against an untrained baseline.

Provide local NumPy extraction using the saved model and a demonstration that
passes actual model predictions (never reference substitutions) through the
existing ADJ CPU engine and exact replay. Record failures/abstentions too.
No physician labels, network inference or cloud model endpoint are prerequisites.

Development refinement: the first 2,000-step checkpoint improved synthetic dev
F1 but still failed plain shorthand diagnostics. Retain that checkpoint and
stop its longer requested run before final test evaluation. Increase plain
subject/time-defaulted clauses in training only, including explicitly reported
weekly methotrexate wording; keep original dev/test JSONL bytes unchanged.
Allow local checkpoint continuation via the existing validated head-remapping
adapter, recording parent manifest/weights and a fresh optimizer. This is a
data/model software update, not an exact optimizer resume or a blind diagnostic
benchmark. Retain all earlier failed diagnostics and interrupted-run records.

## Explicit CPU alias grounding

Retain the completed raw neural test, including its concept-ID errors. Add an
optional pure CPU normalizer over the model's already selected source spans.
Match exact declared aliases with word boundaries; discard strictly nested
short aliases in favor of their explicit longer phrase. Resolve only a single
unambiguous canonical value. Preserve the predicted relation when its type is
allowed for that value; select the sole allowed type if unique, otherwise
withhold. Preserve assertion kind, polarity, certainty, subject, time and spans.
Never recover a missing span or repair a qualifier from reference labels.

Store the unreviewed alias table as a separately content-addressed asset. Record
its identity, matched byte evidence, raw neural completion and every CPU change
or withheld interpretation. Unknown/ambiguous aliases remain source gaps rather
than invented facts. A table update can rerun normalization of saved raw output
without new model inference. This is a hybrid reader, not a claim that the
neural model learned the corrected entity IDs.

Keep raw and hybrid results separate. Because the original raw test has now
been observed, freeze a new prospective set before implementing the normalizer:
512 synthetic notes, four new realization families, shared catalog/components,
no exact training/dev note or clause collisions. This remains synthetic and
assistant-authored, not independently adjudicated medical accuracy. Use only dev
for any decoder policy decisions, retain all prospective predictions, and run
the actual hybrid outputs through native ADJ and offline replay.

## Verification and host boundary

Pure generation/validation receives explicit catalog/seed/settings. Filesystem,
clock, numeric FFI and selected native-process effects stay in explicit CLI
adapters and declared capability manifests. Outputs use fresh private roots and
exclusive writes. Validate data before JAX allocation; reject schema/context/
provenance/hash mismatches. Check source identities before checkpointing and
publication. Existing strict replay/model guards remain unchanged.

Test determinism, balanced coverage, UTF-8 spans, split isolation, deduplication,
tamper refusal, training opt-in and a tiny actual gradient-update/checkpoint
roundtrip. Validate runtime with recorded CPU training and native replay. Add
model-free tests to lightweight CI, document commands and publish measured
results and limitations in the existing research PR.
