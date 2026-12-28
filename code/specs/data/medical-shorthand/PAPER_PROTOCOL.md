# Study protocol: local medical extraction with reusable ADJ rulebooks

This is an experimental design, not a completed study or a preregistration of
the already observed pilots. The present PR supplies an executable foundation,
compact-reader training experiments, local candidate rulebook/reader assets,
and positive/negative pilot artifacts. It does not establish frontier-level
medical accuracy, clinical validity, or dependency-indexed cross-case correction
locality.

## Current engineering milestone: finish bounded MYCIN

The current priority is the reproducible
[MYCIN consultation](mycin_session/README.md): meningitis and bloodstream
source-identification assets, a compact byte reader, typed CPU follow-up,
candidate coverage constraints and immutable replay. This precedes wider
specialty extraction. Its assistant-synthetic holdout and fixed development
controls are engineering evidence, not the confirmatory medical study below.
In particular, no frontier clinical comparison or physician-adjudicated
real-text accuracy has yet been established. Clinical LR calibration and dose
validation are not claimed. Review exact draft clauses and source populations
before designing a medical accuracy study around them.

## Completed full-coverage follow-up

The [full-corpus experiment](evidence/full-million-curriculum-v1/README.md)
completed 37,500 CPU updates covering every original million note and 100,000
new targeted notes. Its selected reader improves fresh synthetic grounded joint
F1 from 73.81% to 94.61%, but targeted development layouts regress from 28.23%
to 19.51%. Different fixed layout families create a large development/test
difficulty gap. Preserve this negative result alongside the gains; neither is
an independently reviewed medical result. This single-seed combined update is
an engineering follow-up, not a causal ablation or preregistered clinical study.
Full reports, predictions, immutable native cases, cold offline checks and a
review guide are available. Future studies must retain these now-exposed splits
as regression data and prospectively fix fresh evaluation families.

## Source-informed million-note engineering experiment

The [source-million evidence](evidence/source-million-v1/README.md) records
1,000,000 training notes plus 2,048 development and 2,048 test notes. Licensed
medspaCy cues, Synthea formatting and twelve previously exposed CC BY TRAIN
reports inform the controlled renderer; intended patient facts are invented.
The experiment exercises 58 MYCIN concepts and a 128-byte context. Its scale
and exact-byte labels do not create a million independent clinical sources.

The CPU adaptation is a single seeded warm-start experiment. A 12,000-update,
batch-32 run sees 384,000 distinct examples, and the development-selected reader
may have seen fewer. Keep selected-checkpoint exposure distinct from full-run
exposure. Checkpoint and threshold selection use the unchanged single-pass
development endpoint. Optional clause rereading was designed after observing a
development pilot and must have a separate test report with its extra forward
passes; it is not a preregistered confirmatory comparison.

Use strict joint span-and-attribute F1 and exact-note accuracy for extraction,
then report CPU terminology grounding separately. Byte validity and replay
agreement are structural endpoints, not substitutes for semantic correctness.
Fixed development controls checking active-observation projection do not measure
the full parse: withholding a finding can pass an empty-projection control.
Retain every held-out prediction and failure, including scope/time errors.

A later paper should compare a symbolic abbreviation/context matcher as well
as neural baselines: a controlled renderer's language can be easier for a
purpose-built inverse parser than real notes. Freeze independent real-text
tests, strong-model comparators and multiple-seed/data-size ablations before
making accuracy, scaling or frontier-equivalence claims. This engineering run
does not supply those comparisons.

## Full-coverage curriculum extension

The [curriculum specification](../../ADJ-FULL-CORPUS-CURRICULUM-V1.md) fixes a
follow-up that preserves the original million and published reader, adds 100,000
targeted notes, and processes every original and targeted note before deployment
selection. A single permutation of 1,100,000 notes followed by 100,000 balanced
rehearsal draws gives 37,500 updates at batch 32. Eligible checkpoints begin at
update 34,375. Save optimizer state and the best eligible ancestor so exact
continuation does not discard a stronger earlier checkpoint.

Targets cover questions, uncertainty, denial versus observed negative values,
subject/time changes, repeated concepts, multiple clauses and canonical binding.
Limited plausibility filtering applies only to the new targets. The original
corpus, including awkward combinations, remains unchanged. New 2,048-note
development and test sets mix new target layouts and fresh original-grammar
scenarios. Report both strata. Since earlier error analysis inspected the old
test, it is exposed secondary regression data and cannot select this reader.

This is a combined full-coverage/targeting experiment, not an ablation separating
those effects. Intended labels remain assistant authored. A million unique
combinations do not establish linguistic or clinical diversity. Preserve raw
span failures, confidence withholding, grounded outputs and negative results.
The [historical launch record](evidence/full-million-curriculum-v1/RUN.json)
and [clinical review guide](evidence/full-million-curriculum-v1/REVIEW_GUIDE.md)
define what was planned and what reviewers should assess.

## Proposed first confirmatory clinical task

**Medication contraindication and dose-constraint screening for a small adult
antibiotic formulary.** Given a short, messy chart and a proposed medication /
regimen, return `passes_the_tested_checks`, `violates_a_rule`, or
`needs_more_information`, with the supporting chart spans and rule derivation.
Passing the specified checks is not a claim of overall prescribing safety.

Freeze the population, formulary, rulebook and required inputs before the
confirmatory evaluation. Clinical reviewers must define which allergies,
measurements, interacting drugs, dates, missing data and uncertainty actually
matter for that fixed scope. The study does not require diagnosing the patient
or selecting treatment across all medicine.

This task makes extraction consequential: negation, family versus patient
history, historical versus current observations, drug names, doses, units,
renal measurements, contradictions and unanswered questions can change whether
a check is answerable. It also gives the CPU engine genuine constraint and
rule work rather than asking the model to narrate its own conclusion.

Existing starting points, requiring clinical review for this study:

- [ADJ106 tiny byte-pointer extractor](../adj106-pv-causality/extractor/FINDINGS.md),
  a 677,836-parameter baseline with recorded strengths and real-prose failures;
- [existing chart-to-constraint work](../mycin-2026/treatment/antibiotics/chart_to_cop.py),
  grounded contraindication/dose-cap assets and the formulary CAS;
- [CPU-first provenance/correction specification](../../ADJ-CPU-FIRST.md).

These assets are not evidence that the new proposed task is already solved.

## System boundary

```mermaid
flowchart LR
  N[Original local chart bytes] --> E[Small local extractor]
  E --> V[Typed facts, uncertainties and queries with evidence]
  V --> G[Grounding and validation gates]
  C[Versioned rulebook in local CAS] --> A[ADJ CPU engine]
  G --> A
  A --> R[Result and proof trace]
  R --> L[Replay record and dependency index]
  L --> X[Scoped correction and affected-result recomputation]
```

The extractor interprets language. ADJ applies the installed rules and performs
supported arithmetic/constraint solving. The CAS supplies the same tested
knowledge to successive cases, without re-eliciting it from a model. Missing
knowledge or missing patient evidence remains an explicit unresolved result.
An explanation is a projection of the executed proof, not a separate model's
rationale. Replay consumes the recorded interpretation, not a fresh generation.

## Shared rulebook CAS contract

Store immutable, content-addressed rulebook packages, including:

1. Exact ADJ source, versioned vocabulary/normalization assets and their hashes.
2. Pinned source documents, byte citations, licence and provenance metadata.
3. Validation tests, negative controls and review records for that version.
4. Compiler/engine/numeric-semantics identities and any compiled artifact keys.

A case references a specific rulebook package digest. A human-readable version
name or URL alone is not an identity. Compiled-cache keys also include compiler,
target and execution-semantics identities; a source match alone is insufficient.
Revalidate object hashes on read. A digest establishes identity, not clinical
validity or authorship. Clinical approval and authenticated publication are
separate evidence.

New evidence or a corrected rule produces a new package linked to its
predecessor. Existing decisions retain their original dependency pins. Updating
new cases to a different rulebook is explicit. A missing object in offline mode
fails closed; it must not silently trigger fresh model-generated knowledge.

The parent demo retains content-addressed source/policy snapshots inside each
bundle. The `pointer/` extension now demonstrates a **shared local CAS** for
candidate typed rulebooks and numeric reader checkpoints, source/test lineage,
namespaced multi-package execution, and model-free case revisions/replay. Its
current asset language is positive Datalog over atoms; quantities and unit
arithmetic are not yet exposed through this authoring interface. The inherited
MYCIN source quote drives a categorical dose-review control, not a complete dose
calculation or a validated prescribing decision.

The recorded authoring pilot also demonstrates a failed scope test: two findings
about the mother activated a rule that passed eight earlier controls. The
expanded thirteen-case suite exposes it. A typed input-view contract fixes the
scope on CPU with unchanged model-authored rules and zero new model calls; its
interface snapshot is cited separately from the clinical warrant. This is a
structural correction experiment, not evidence of clinician-approved knowledge.

This does not establish authenticated publication, clinical rulebook validation,
guideline currency/applicability, native compiled-cache reuse, or automatic
cross-case update propagation. Current source/code/binary pins deliberately
reject mismatched execution versions; an unchanged recorded typed draft can be
recompiled on CPU without another model call, with that new producer identity
recorded explicitly.

## Correction locality

Record the inputs each decision actually consulted: fact IDs, rule versions,
source/vocabulary slices, queries, failed lookups and negative assumptions.
Successful-proof leaves alone cannot identify every affected decision: adding
a rule or fact can change a previously empty query or negation result.

Test three correction classes separately:

| Correction | Expected scope | Required evidence |
|---|---|---|
| One chart interpretation override | Decisions consuming that case-scoped fact | Predicted affected IDs, corrected citations, unchanged unrelated records |
| One rule/source revision | All decisions whose positive or negative dependencies can change | Conservative invalidation, recomputation and comparison with a full-run oracle |
| Extractor retraining | Potentially every future extraction | Full evaluation; no assumed local correction radius |

A common rule may legitimately affect many cases. The claim is that the scope
is explicit and measurable, not that every correction is small. Measure affected
set recall/precision, count of recomputed decisions, bytes changed, latency and
memory against full recomputation. Missing dependency coverage is a failed
locality result. Never infer clinical correctness merely from replay agreement.

## Data and model study

- Establish an independently adjudicated, licensed/de-identified **real-text**
  evaluation set for the frozen task. Group splits by patient/source and scenario
  family before augmentation; deduplicate across splits. Hide test sources from
  generation, error mining, threshold tuning and teaching prompts.
- Use structured specifications to guide local permissive teachers, then verify
  the resulting text and labels independently. A sampled intended label is not
  automatically true of the rendered prose. Retain rejection counts and costs.
- Train the existing tiny baseline and selected larger compact extractors with
  matched data/compute comparisons. Compare real-only, synthetic-only and mixed
  training, and several accepted-data sizes. Choose sizes and seeds before the
  confirmatory run. Do not use the live demonstration note as training data.
- Include abbreviations, typos, missing context, negation, wrong experiencer,
  temporal changes, conflicting statements and near-miss queries. Unannotated
  text in partially labelled real data is not automatically a negative example.
- Fix sample sizes from the target error rate, expected uncertainty and clustered
  design. A single case or a handful of real documents cannot establish medical
  generalization or noninferiority to a frontier model.

## Comparators and endpoints

Give all systems the same chart, pinned rulebook knowledge and output contract.
Evaluate a named, version-pinned frontier baseline, a frontier extractor plus
ADJ, the local extractor plus ADJ, and relevant ablations. Include a strong
tool-assisted frontier baseline when available; do not attribute unequal tool
or knowledge access to model intelligence. Frontier calls in a later study
need separately approved data handling and compute access.

Primary endpoints are clinician-adjudicated outcome correctness and critical
extraction precision/recall, including `needs_more_information`. Report useful
coverage alongside selective accuracy so abstaining on everything cannot win.
Predefine a clinically justified comparison margin before seeing test results;
use paired, patient/source-clustered confidence intervals and report subgroup
and severe-error results. Report strict semantic-and-span scores separately
from relaxed overlap and byte-anchor validity.

Secondary endpoints: calibration, unsupported claims, time/subject/negation
errors, p50/p95 local CPU inference and engine latency, peak RAM, model/storage
size, offline cold start, proof coverage, replay equality, CAS cold/warm reuse,
and correction cost. The 96 GB Mac is a development machine, not the assumed
minimum deployment computer. Measure representative 8–16 GB endpoint hardware
and specify the CPU/runtime/quantization configuration actually tested.

## Publication evidence

The initial real-text handoff in `clinical_review/` uses twelve original ADJ106
training articles and 31 paragraphs. It is annotation calibration and potential
training material, with no model predictions or reviewed labels at preparation.
Original validation/test reports remain excluded. These previously exposed,
formal case reports cannot establish blind generalization or shorthand
performance. They were not selected for the proposed adult antibiotic formulary
eligibility criteria. Their clinical extraction review is separate from medical
validation of a candidate rulebook or the confirmatory study.

Release the code, fixed evaluation protocol, executable tests, version manifests,
synthetic examples permitted for redistribution, and aggregate real-data results.
Retain private source records where required rather than publishing patient
notes. Include failed generations, unavailable data, exclusions and negative
experiments. Related-work review and a substantive held-out comparison are
needed before claiming novelty or selecting a submission venue.

The intended paper claim, **if the experiments support it**, is that a compact
domain extractor plus reusable, tested knowledge and CPU reasoning can approach
strong-model performance on the bounded task while providing measurable audit,
offline execution and correction properties. The present PR is the foundation
for that test, not a paper claiming the outcome in advance. The new compact
reader pilots and automatically screened synthetic source families must be
reported as exploratory infrastructure experiments. In particular, valid byte
pointers and fully verified CPU traces can coexist with incorrect semantic
extraction; the failed first student is retained as evidence of that distinction.

The subsequent 655,260-parameter transfer/update pilots also fail generalization
(strict synthetic joint F1 0.034 and 0.087; zero completely correct test notes).
The dataset scale demonstration produces 100,000 distinct training compositions
from only forty training source families. All three checkpoints, predictions,
raw rejections, repair lineages and correction/replay artifacts are retained in
[the exploratory results](evidence/pointer-2026/RESULTS.md). These observations
motivate independently adjudicated real text and broader source diversity; they
do not support a medical accuracy or frontier-comparison claim.
