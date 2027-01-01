# Full-million CPU adaptation with a targeted synthetic curriculum

Preserve the published source-million corpus, reader, runtime and case evidence.
The previous run consumed 384,000 distinct original notes. This experiment must
consume every one of the original 1,000,000 notes and all newly accepted targeted
training notes before a checkpoint is eligible for final deployment selection.
Adding targeted data must not starve original examples through random sampling.

The [completed evidence](data/medical-shorthand/evidence/full-million-curriculum-v1/README.md)
records the specified full-coverage run. A post-selection development diagnostic
was added to make the unexpectedly large format-dependent development/test gap
explicit; it changes no model, threshold, selection or test method. Fresh
synthetic gains coexist with targeted-development regressions. This diagnostic
extends reporting, not the training/evaluation protocol.

## Data and evaluation boundary

Add an adjacent `source_curriculum` experimental application rather than changing
the frozen source renderer/trainer. Use the same 58-concept catalog, seven frame
attributes, 128-byte context, architecture and existing CPU alias normalizer.
Create 100,000 new targeted notes, balanced across questions, uncertainty,
denial versus observed negative values, subject/time switches, repeated concepts
and multiple clauses, and canonical binding rehearsal. Generate intended frames
with exact UTF-8 spans. Never truncate a clause or substitute expected frames
for actual model inference.

Restrict requested-result concepts to queries; avoid denial of already negative
values and implausible family-age combinations in the new target set. Keep
scope and time explicit. This plausibility screening is limited and does not
establish clinical validity. The original million remains unchanged, including
its known awkward combinations. No private records or new model/service calls.

Use a disk-backed exact normalized-note/clause index against the entire original
corpus and all its held-outs, then the new corpus. Reject contradictory labels,
duplicate notes and exact clauses crossing partitions. Retain semantic-case
partitioning and assign new target realization families to splits beforehand.
New development and test sets mix fresh original-grammar scenarios and new
target families. They are controlled synthetic holdouts with shared language
components, not independently adjudicated real text. The original test was
inspected to identify error categories; label it exposed secondary regression
data and never use it for checkpoint/threshold selection.

Publish the completed target manifest last. Record count/bytes/hash of each
bounded gzip shard, source/catalog/base-manifest identities, deterministic seeds,
rejected candidates, state/family counts and every generation implementation
dependency. Validate and record the same captured manifest bytes. Regenerate
accepted rows to check labels. Preserve source licenses and attribution through
the existing corpus/source bank.

## CPU training and recoverability

Warm-start the published step-12,000 reader with new AdamW, explicitly distinct
from exact resume. Verify its manifest/weights, the original run's dataset/code
identities and all original signed-int16 cache hashes and shapes before reuse.
Encode targeted rows with the same schema/config into a separate signed cache;
only minibatches enter JAX. Verify caches again before final evaluation.

The primary schedule is one seeded permutation of the concatenation of the
original million and 100,000 targets, followed by 100,000 rehearsal draws split
equally between original and targeted data. At batch 32 this is 37,500 updates.
The coverage boundary is update 34,375. Explicitly record both original and
target draw/unique counts and completed passes; do not confuse sampler wraps
with completed epochs or the selected checkpoint's exposure with the full run.

Monitor development scores periodically; include checkpoints at full coverage
and at the end. Choose thresholds on new development only and choose the final
reader only among checkpoints with complete original and target coverage.
Preserve partial-coverage checkpoints as exploratory evidence. Evaluate the
new raw/grounded test and the exposed old regression set only after selection,
retaining every prediction, rejection and failure plus parent comparators.
Do not tune the released method against these new test results.

Save safe numeric optimizer leaves alongside inference checkpoints, with hashes,
bounded shape/dtype checks and a recorded deterministic sampler identity. Resume
into a fresh output root from an exact checkpoint, preserving parent lineage and
the full deterministic draw position; never pickle or silently reset optimizer
state while claiming exact resume. Intentional partial-stop support exists to
test interrupted versus uninterrupted updates. No held-out scoring on partial
runs. Bind optimizer state to the exact inference checkpoint and training plan.

Record CPU device, numeric versions, wall/process resources, source identities,
batch-index digest and actual per-source exposure. Freeze the implementation
throughout a run, retain original checkpoints and preserve the old native binary
epoch. Test warm start, actual gradients, full coverage, exact resume, malformed
state/cache rejection, byte labels, split isolation and source/manifest drift.

## Application boundaries and release

Pure curriculum rendering and sampler planning accept inputs explicitly. Host
source/index/cache/checkpoint adapters live in application modules and declare
their effects; generated scoped capabilities and complete native/transitive
analysis remain gaps. Fresh private roots, exclusive bounded files and no network
fallback are required. Hashes establish identity, not authorship or medical truth.

After training, install the selected reader in CAS, run the existing fixed
medical controls through real inference and native ADJ, and test cold replay
with the frozen runtime. Update the existing PR, keep it unmerged, and publish
measured improvement or regression honestly. Clinical rules remain unconfirmed,
LR scores uncalibrated and doses illustrative; frontier equivalence and medical
accuracy require separate real-text review and comparison.

## Hosted numerical dependency admission

The frozen local experiment uses NumPy 2.2.6, JAX/jaxlib 0.4.38, Optax 0.2.4
and Chex 0.1.90. The repository's current trusted Python-tool inventory has not
approved these five names. A requirements-file installer also hides names from
the central pin inventory and is explicitly rejected. Expose the required names
and versions inline; do not alter the active numerical stack to match the
central Python-3.13 resolver's suggested newer versions.

Before hosted numerical acquisition, run the unchanged standard-library
dependency admission check against the trusted origin/main baseline. Make the
existing numerical/native job depend on that prerequisite. An unapproved stack
must produce a failed prerequisite and blocked numerical qualification, never a
successful result or a silent skip. Preserve every existing test command.

Publish a concrete owner-review packet with the exact qualified interpreter,
direct versions, selected-platform transitive closure, public wheel hashes and
licence candidates. Keep the approved allowlists and their monotone guards
unchanged. CI adoption requires the dependency-policy owner's review and an
actual trusted-base policy/hash-pin integration; the feature branch cannot
self-authorize new dependencies. Numerical results measured locally remain
separate from an assertion that all hosted CI is green.
