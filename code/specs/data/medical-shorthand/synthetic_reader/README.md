# Synthetic notes → compact reader → CPU ADJ

This application authors messy synthetic medical inputs and their intended
interpretations, then trains the existing compact byte-pointer model. No
physician labeling or remote inference service is required. The user explicitly
authorized this new assistant-authored tier; historical test-only sources and
human-reviewed clinical export gates remain unchanged.

The catalog contains 33 predicate/concept entries and sixteen realization
families. Meaning is selected before wording: assertion/denial/uncertainty/query,
subject, concept and time. Exact UTF-8 clause spans and source meanings survive
composition. Medication questions establish neither use nor a specific clinical
purpose. Unsupported conditional/overlapping representations are not silently
flattened into this bounded reader's existing contract.

## Generate and train

From `code/specs/data/medical-shorthand`, use the dependencies pinned in
`pointer/requirements-train.txt` in an isolated environment:

```sh
python -m synthetic_reader.app generate /private/corpus --count 100000 --eval-count 256
python -m synthetic_reader.app audit /private/corpus
JAX_PLATFORMS=cpu OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=4 \
  XLA_FLAGS='--xla_cpu_multi_thread_eigen=false intra_op_parallelism_threads=4' \
  python -m synthetic_reader.train /private/corpus /private/run \
    --allow-assistant-synthetic --steps 6000 --batch-size 32
python -m synthetic_reader.app extract /private/run/student /private/note.txt /private/extraction
```

All roots must be fresh. The corpus contains actual JSONL train/dev/test files,
the authored catalog, provenance and hashes. The loader regenerates records to
check labels and spans as well as hashes and split isolation. Counts distinguish
compositions, clauses and independent realization families. The current bound is
100,000 training notes per corpus, not an unbounded streaming implementation.
Generation/auditing need only the standard library; training/inference use local
numeric libraries. Source identities freeze at import and are checked before
work and publication.

Training reuses the unchanged seven factorized meaning heads, byte BIO evidence
selection and bounded numeric checkpoint loader. It initializes randomly, saves
immutable periodic inference checkpoints, chooses checkpoint/abstention on dev,
and retains every final test prediction and an untrained baseline. Optimizer
state is not saved; a checkpoint is not an exact interrupted-run resume.
`--initial-student /private/previous-checkpoint` continues from a validated local
model, recording parent hashes and remapping label columns with a fresh
optimizer. The train-only refinement emphasizes short clauses with default
patient/current scope and retains reported weekly MTX wording inside evidence;
it does not add a separate learned frequency field. Dev/test wording is unchanged
by this refinement. The recorded first run was stopped after its 2,000-step
checkpoint because plain diagnostic notes remained poor despite 85.5% dev F1;
those diagnostics are development inputs, not independent test performance.
Seeds/versions/hashes support reproduction, not cross-platform bitwise identity
of floating-point retraining. Inference uses NumPy and no JAX.

## Execute and replay

Optional **CPU alias grounding** separates canonical entity identity from the
neural reader's evidence/state predictions:

```sh
python -m synthetic_reader.app extract /private/run/student /private/note.txt /private/extraction \
  --alias-catalog /private/corpus/catalog.json
```

Literal, case-preserving aliases identify canonical values inside already
selected neural spans. Explicit longer phrases dominate nested shorter aliases.
Unknown/multiple entities and ambiguous relation types are withheld. The table
supplies allowed relation types; it preserves an allowed predicted type or uses
the sole allowed type. It never changes span, assertion kind, polarity,
certainty, subject or time, and never recovers a missing span. This is a hybrid
pipeline: canonical IDs corrected by CPU are not claimed as neural accuracy.
Alias meanings remain an unreviewed draft, and exact alias matching is not a
general-purpose medical terminology resolver.

```sh
python -m synthetic_reader.demo /private/corpus /private/run/student /private/demo \
  /path/to/adj-lang-cli /path/to/adj-verify --count 4 --cpu-aliases
```

The first held-out notes are selected before inference. Actual compact-model
predictions enter the native CPU engine with the twelve existing unconfirmed
review cards installed as two candidate CAS assets. Failed predictions and
abstentions are preserved, never replaced with reference interpretations. Cases
bind raw model completions, the separately content-addressed alias table and
every normalization change/withholding. CPU normalization replays from saved raw
output without neural inference; changing that table does not retrain weights.
The demo explicitly checks that upstream alias recomputation. Generic
`pointer.cli replay` and its cold replay check only the saved final
interpretation-to-ADJ stage; they do not independently revalidate auxiliary
alias objects. Inference loads the exact installed CAS reader, so a later
replacement of the original checkpoint path cannot change its identity.
The table cannot repair an incorrectly interpreted negation, subject or time.
Cases
retain compiler records, proofs and exact replay. Fresh Linux socket-denied
replay must load no neural runtime. Some notes trigger only workflow
clarification/source-gap rules, not medication flags. The separately run
rulebook controls do not establish clinical truth.

## What evaluation establishes

Twelve realization families are training-only, two dev-only and two test-only.
Normalized note and clause collisions across splits are rejected. Medical
aliases, qualifier vocabulary and phrase components are shared. This measures
**synthetic realization-family generalization**, not independent clinical text,
unseen concepts, arbitrary shorthand or frontier-model performance. Unmarked
assertions default to current; unmarked subject defaults to patient. Alias
meanings are declared supervision within this catalog, not global resolution of
ambiguous clinical abbreviations. Clinical validity and Mac latency remain
unmeasured. The earlier richer 32-example bank remains separate and untrained.

Raw and hybrid evaluation are always reported separately. The initial raw
256-note test was observed before alias grounding was added. A prospective
512-note set with four new realization families was frozen before implementing
the normalizer; it shares known aliases/phrase components and remains synthetic,
not clinical or independent human-adjudicated gold. All rows/predictions are
retained. The normalizer accepts no reference labels.

```sh
python -m synthetic_reader.evaluate /private/run/student /private/prospective.jsonl \
  /private/corpus/catalog.json /private/evaluation --label 'prospective synthetic evaluation'
```

```sh
python -m unittest synthetic_reader.test_data
python -m unittest synthetic_reader.test_training
python -m unittest synthetic_reader.test_normalization
ruff check synthetic_reader
```

Pure generation receives explicit catalog/seed/settings. Files, clocks, numeric
FFI and native processes are explicit application effects declared in
`required_capabilities.json`. Broad argv-selected static scopes do not establish
OS confinement. Generated host interfaces and complete transitive effect
analysis remain gaps; existing native supervision and offline checks are
separate controls. There is no network inference or download fallback.
