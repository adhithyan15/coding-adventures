# Byte-Grounded Local Interpretation and Replayable CPU Reasoning

Adhithya Rajasekaran

Independent Researcher

Technical report v0.1 - 22 December 2026

## Abstract

We investigate an architecture for local interpretation of short medical text
and explicit CPU execution of reusable clinical rule assets. A compact neural
reader proposes facts, uncertainties and questions with exact source-byte
citations. Deterministic validation, terminology grounding and compilation into
ADJ, a small rulebook language for auditable adjudication, connect those
interpretations to content-addressed rulebooks, missing-evidence questions and
immutable replay. In a controlled synthetic experiment, a
233,875-parameter reader was updated on CPU over 1,300,000 unique training notes.
On a prospectively frozen 4,096-note synthetic test, strict joint F1 increased
from 42.82% to 89.74% for the raw reader and from 48.09% to 94.90% after unchanged
CPU grounding. Raw performance regressed on original-grammar controls, and
unfamiliar layout compositions remained weaker than seen layouts. A separate
showcase retained three fresh reader calls and five cold replays with zero
neural calls; supplied answers and a rulebook revision required no additional
reader inference. The prototype demonstrates bounded GPU-free training and
execution, not clinical accuracy or superior cost at scale. We outline future
research on CPU specialist models loaded on demand, private local adaptation
and task-specific data minimization. Independent clinical evaluation, realistic
baselines and complete workload economics remain necessary.

## 1. Motivation and scope

Many forms of professional casework combine reported evidence, uncertainty,
questions and an applicable body of rules. The rules may yield a decision,
identify a contradiction or expose missing premises that require follow-up.
Clinical consultations provide a demanding example because subject, time,
negation and uncertainty can change which observations are admissible.
We investigate separating language interpretation from execution of an explicit
rulebook while retaining the evidence and software versions used at every stage.

The deployment motivation is GPU independence and data locality. The author has
worked in air-gapped and regulated environments, including work involving HIPAA
and GDPR compliance. A useful architecture should permit sensitive case data to
remain inside an existing organizational security boundary, reuse ordinary CPU
machines and update rule assets without requiring a new language-model release.
The primary economic objective is avoiding dependence on a GPU inference fleet;
limiting resident memory is an implementation consideration rather than the
central research claim.

The present implementation is a medical research prototype with 58 concepts and
a maximum input context of 128 UTF-8 bytes per event. It connects to draft
meningitis and bloodstream-infection rulebooks. It is not a general medical
diagnostic system. Generality across medical specialties or other regulated
workflows is a hypothesis, not an experimental result reported here.

## 2. Architecture and accountability boundary

ADJ (from adjudication) is the author's open-source framework and language for
rule-based reasoning over ambiguous input [4]. A neural model decomposes messy
human text into typed facts, uncertainties and queries, each cited to its source
bytes and carrying polarity and certainty. These are written as an ADJ program,
and the reasoning then runs on CPU. A program can import one or more rulebooks
and controlled vocabularies, and can express logical rules, formulas over exact
arbitrary-precision numbers and likelihood-ratio evidence. Execution either
returns an answer with an explanation and an independently checkable proof, or
shows which missing information would change it. In this report a deterministic
emitter writes the program; a small learned program-writing model is future
work. ADJ itself is not a neural model and calls none.

The implemented flow is: original source bytes; neural interpretation; structural
validation and optional CPU terminology grounding; deterministic ADJ program
construction; CPU rule execution; and a saved case containing the evidence,
assets, programs and outputs needed for replay. The current compiler is
deterministic. A separate learned program-writing model is not implemented.

Each proposed item records its kind, subject, predicate, value, polarity,
certainty and time, together with an exact source span. The validator checks
the source citation and supported representation. Grounding can map a recognized
alias to a canonical observation or withhold an unsupported interpretation.
Neither a matching byte span nor a valid type proves that the text supports the
intended medical meaning. Raw and grounded outputs are therefore evaluated and
retained separately.

ADJ operates on the accepted representation and installed rule assets. The
bounded consultation supports hypothetical evaluations of missing fields and
records the resulting follow-up questions and their program identities. Its
question policy measures counterfactual sensitivity under the installed model;
it is not an expected-information-gain optimum or a clinical test order.
Uncertain, historical, nonpatient and conflicting statements can remain visible
without being promoted to current patient observations.

Case records retain source snapshots, raw and grounded interpretations,
normalization, supplied inputs, rulebook identities, emitted programs and native
outputs. Content addressing binds exact bytes and makes versions distinguishable.
Saved replay reconstructs the computation from recorded interpretations rather
than requesting a new neural generation. Integrity records are not clinical
approvals or assertions of a trusted publisher's identity.

The rulebook and the reader are separate correction surfaces. A supplied answer
can update the evidence state; a rule revision can change execution while
preserving the original extraction and earlier case epoch, an immutable
recorded version of a case. This demonstrates
individual update mechanics. Automatic cross-case dependency invalidation and
the comparative cost of corrections have not been established.

## 3. Reader and controlled training intervention

The reader is a byte transformer with factorized BIO outputs: two layers, width
96, four attention heads and a feedforward width of 288 without feedforward bias.
It contains 233,875 parameters; its saved weight file is 944,596 bytes. The
architecture, 58-concept vocabulary, context limit, decoder, CPU normalizer and
clinical rulebooks were unchanged during the v2 data intervention.

The previous v1 reader had poor performance on metadata layouts. It could end
the cited span before timing metadata, emit metadata as a separate item or lose
subject/time binding. In a development-only paired diagnostic holding 64
meanings fixed, canonicalizing the layout changed v1 F1 from 24% to 100%.
Confidence selection also contributed: grounded F1 on the 1,009 hard development
notes increased from 19.51% at threshold 0.7 to 23.03% at threshold 0.0, leaving
substantial errors. This diagnostic motivated the new training examples.

V2 retained the original 1,000,000-note corpus and all 100,000 prior target TRAIN
notes byte-for-byte, and added 200,000 repair notes. New examples vary metadata
position, field order, separators and subject/time/state contrasts, with whole
qualifying clauses as evidence. Intended labels are checked against the finished
synthetic clause using known syntax and aliases. This is a finite renderer and
checker, not independent clinical adjudication. Source-informed style cues derive
from licensed public material, including twelve previously exposed case reports,
medspaCy resources and Synthea formatting; patient facts in generated notes are
invented. A million combinations do not constitute a million clinical sources.

New development and test sets contained 2,048 and 4,096 notes. They were frozen
before gradients, with seen repair layouts, novel composed layouts and fresh
original-grammar controls. Semantic-case partitioning and normalized note/clause
exclusion checks reduce overlap, but language components and the controlled
ontology are shared. Earlier development and test endpoints are explicitly
exposed regression data; they are not independent new holdouts.

Training warm-started the exact v1 reader with reset AdamW, learning rate 0.0001,
cosine decay to a 0.1 multiplier, weight decay 0.01 and clipping at 1. Batch size
was 32. One permutation covered all 1,300,000 unique notes, followed by 100,000
balanced rehearsal draws: 43,750 updates and 1,400,000 draws total. Only
checkpoints at or after complete coverage at update 40,625 were eligible.
Development selected the final checkpoint at 43,750 and threshold 0.0. Test
results selected no checkpoint, threshold, stopping rule or rendering method.

## 4. Synthetic extraction results

Strict joint F1 requires the exact span and all semantic attributes to match.
Exact-note accuracy requires the complete predicted note representation to
match. The following comparisons evaluate both fixed readers on the same fresh
v2 synthetic test, at their independently selected development thresholds.

| Fresh test stratum | Notes | v1 raw F1 | v2 raw F1 | v1 grounded F1 | v2 grounded F1 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Seen repair layouts | 1,033 | 25.56% | 99.59% | 31.17% | 99.69% |
| Novel composed layouts | 1,659 | 13.67% | 84.80% | 15.84% | 88.84% |
| Fresh original grammar | 1,404 | 95.80% | 89.11% | 97.04% | 99.03% |
| All | 4,096 | 42.82% | 89.74% | 48.09% | 94.90% |

Grounded exact-note accuracy increased from 38.16% to 92.72%. The new grounded
representation recovered 6,272 of 6,613 intended frames, with 94.96% precision
and 94.84% recall. These denominators describe controlled synthetic notes,
not independently sampled patients or clinical decisions.

Raw original-grammar F1 regressed from 95.80% to 89.11%, including value-binding
errors. The unchanged CPU grounding layer repaired many such errors. On the
exposed old original test, raw F1 also fell from 96.99% to 92.75%, while grounded
F1 rose from 97.56% to 99.43%. The combined system result must not be attributed
to neural accuracy alone, and the intervention did not remove all regressions.

At a matched threshold of 0.0 on the 1,009 exposed hard-layout development notes,
raw F1 increased from 17.73% to 100% and grounded F1 from 23.03% to 100%, with all
1,954 intended full-span frames recovered. This supports repair of identified
failure families. Its exposed status precludes treating it as confirmatory
generalization evidence. Novel compositions remain materially weaker on the
fresh test. One combined data update and one seed do not isolate the causal
contribution of targeting, additional data, warm start or sampling.

Figure 1 in the appendix shows the measured development curve and aggregate comparison.

## 5. GPU-free execution and replay evidence

The completed run used a local CPU numerical environment on a shared Linux
host. Recorded trainer wall time was 16,655.54 seconds, or 4 hours 37 minutes
35.54 seconds, with peak RSS of 3,505,410,048 bytes (3.26 GiB). The complete Bash
worker, including surrounding preparation, took 4 hours 45 minutes 40.66 seconds.
These observations establish feasibility for this bounded model and workload;
they do not estimate the cost of larger specialty models or clinical deployment.

A fresh NumPy CPU process measured p50 13.01 ms and p95 40.77 ms over 240 timed
reader/grounding calls on eight repeated synthetic development notes, after
eight warmups. Peak process RSS was 33,583,104 bytes. This shared-host measurement
excludes native reasoning and question generation. It is not complete pipeline
latency, an independent clinical workload, a Mac measurement or a GPU comparison.

A separate end-to-end showcase used the exact saved v2 reader for three fresh
controls: metadata family/history scope, bacteremia shorthand and correlated
meningitis findings under an existing baseline rulebook. A supplied typed answer
and a switch to an existing dependency-adjusted rulebook required zero new model
calls. All five resulting case epochs replayed in cold standard-library Python
processes with zero model calls and no neural runtime loaded. A further replay
validated a case after private extraction from the downloadable showcase archive.

The new showcase made three reader calls and loaded no JAX. Two supplemental
uncertainty/query examples are actual saved development predictions from the
previous run, explicitly separated from fresh showcase calls. No reference
interpretations were substituted for actual model outputs. Research profiles
and typed answers were supplied inputs, not inferred findings.

Replay ran under the existing Linux socket-denial wrapper. This observes an
offline execution path; it does not establish complete OS confinement or
regulatory compliance. Numerical inference/training dependencies remain explicit
local tooling. Standard repository CI installs no numerical packages and tests
the smaller standard-library/native-fixture contract; it is not complete
numerical model qualification.

## 6. Proposed scaling: CPU specialist models loaded on demand

The proposed next architecture uses a small high-recall scanner to request one
or more named specialist readers, such as Pediatric Oncology. Separately trained
specialists reside on local disk and are loaded when needed, operate on original
source bytes and produce a shared typed representation. A rulebook registry
declares accepted concepts, required evidence and executable interfaces. A
deterministic compiler, or a constrained plan proposer followed by validation,
connects those outputs to the CPU engine. This is model-level specialist routing;
it does not require experts to be internal layers of a jointly trained LLM MoE.

The objective is avoiding GPU dependence for both deployment and feasible local
adaptation. Coarse routing aims to restrict neural work to the interpretation
needed by a case, while reusable rule assets carry explicit decision logic.
The scanner, a Pediatric Oncology specialist, multi-expert orchestration and
learned program planning are not implemented or evaluated in this report.

Routing should support overlapping specialties, uncertainty and fallback rather
than irrevocable single-label triage. Experts must preserve source provenance
and may disagree; agreement is not a substitute for truth. The engine should
distinguish evidence absent from the source, which requires a question, from
present but inadequately interpreted evidence, which may justify another reader.
Finite budgets and unresolved states are necessary to avoid unlimited rereading.
Clinical validity does not follow from naming a model an expert.

GPU-free operation and lower total cost are separate claims. A future economic
study must include scanning, loading, parsing, compilation, rule execution,
questions, audit storage, training and review. CPU workloads and GPU baselines
must be matched for accuracy, abstention coverage, throughput and latency targets.
Well-utilized batched GPUs may be economical; spare CPU capacity is not assumed
to be free. No comparative cost advantage at scale is established here.

## 7. Local adaptation and data minimization

A prospective deployment can distribute public/synthetic base experts while
training specialty adaptations privately on an organization's own machines.
Source records, annotations, local checkpoints and case-level replay artifacts
can remain inside that boundary. No automatic export of patient notes or locally
trained weights is part of this proposed deployment model. Distribution of
public rule/model updates need not require exporting private case data.

PII-aware learning is a future objective: identify irrelevant identifiers and
retain only the evidence required by a query. Removing names is different from
discarding clinically necessary demographics or chronology. For example, a
coarse age representation may be needed while a name is not. Any local derivation
of age from birth and encounter dates needs explicit input provenance and a
recorded computation. Original source offsets can remain local without copying
unneeded identifiers into the task representation.

Task relevance and privacy policy require separate controls. Teaching an output
schema to omit identifiers does not prove that training inputs cannot be
memorized. Health facts can remain sensitive even without direct identifiers.
Private weights and detailed error records are not assumed safe to publish.
Local training, enforcement of export policy and any privacy-preserving sharing
mechanism require separate evaluation. This report used synthetic facts and
public licensed context material, not private clinical records.

## 8. Related work and research claims

Program-aided language models already separate natural-language interpretation
from an executable runtime [1]. Recent work converts NICE guidelines into
inspectable executable models with expert review [2]. Classical expert systems,
span extraction, rule engines and content-addressed storage supply substantial
precedent. We do not claim invention of any of these ingredients or establish
a first-of-kind result through a focused literature check.

The contribution of this report is an inspectable implementation and measured
bounded experiment combining a very small source-grounded reader, separately
reported CPU grounding, reusable versioned rules, CPU follow-up and immutable
execution records. Lower correction cost and GPU-free specialist scaling remain
research hypotheses. Strong retrieval-augmented LLM baselines can also update
guideline sources without retraining; comparative correction studies must include
those realistic alternatives.

## 9. Limitations and next evaluation

Independent clinician-adjudicated real-text accuracy is the principal missing
evaluation. A prospective study should freeze task scope, unused sources and
review procedure before testing. Current public training sources and all exposed
development/test sets must remain excluded from claims of a new untouched test.
Licensed case-report prose and realistic shorthand should be evaluated separately.
Private clinical evaluation can occur locally, with authorized aggregate reporting
rather than transport of patient records to a cloud service.

Further requirements include simple parser baselines, strong frontier models
under the same output contract, matched grounding and rulebooks, multiple seeds,
matched-compute targeting ablations, routing-oracle comparisons, unfamiliar
vocabulary, long-context/state decomposition and calibrated abstention. Report
subject/time/negation errors as well as aggregate F1. Quantify correction effort,
changed artifacts, affected cases and unintended regressions instead of assuming
that modularity guarantees cheap or safe updates.

Draft clinical likelihood ratios are uncalibrated, treatment constraints and
doses are illustrative, and expert review is required for scope and guideline
currency. Native binary hashes bind saved replay; other builds require new case
epochs. Content hashes do not establish publisher authority. Generated scoped
capability interfaces and complete transitive-effect analysis remain gaps.
The results establish neither HIPAA/GDPR compliance, clinical deployment readiness,
frontier equivalence nor generality across regulated work.

## 10. Artifact availability and disclosure

Code, selected reader, all sixteen final prediction payloads, run configuration,
failure analyses, frozen runtime, native programs and content-addressed storage
(CAS) evidence are in the
public research PR [3]. The v2 evidence is pinned to commit
`5ce396a99b8504faaba4ece8845f6bddc3c3bdb4`; the later showcase is pinned to
`50334794a913cc59c41cefb6d5786968e53434f6`. These identify artifact versions,
not external archival deposits or peer-reviewed publications.

Complete training and showcase archives are prepared, with public hash receipts
in the repository. A persistent public dataset/software deposit is not yet
completed. The training kit contains complete corpora, prior targets, distinct
warm-start and cache-authority readers, numeric optimizer checkpoints, licenses
and reproduction commands. Exact Linux native executables are not bundled.
Readers can inspect the saved execution without neural inference; new inference
requires a selected local numerical environment.

AI assistance was used for implementation, synthetic-data and draft-rule authoring,
experimentation and manuscript preparation. Synthetic intended labels are not
clinician gold. No independent clinical review or frontier comparison has been
completed for these reported experiments. The named human author must review
the report and assumes responsibility for any eventual public submission.

## 11. Conclusion

A compact byte reader can be trained on CPU and connected to explicit medical
rule execution, missing-evidence questions and model-free replay. Targeted
synthetic data repaired identified metadata failures while leaving measurable
generalization gaps and raw-reader regressions. The implemented separation makes
interpretation and rule changes inspectable. CPU specialist routing, private
local adaptation, data minimization and lower operating cost at scale are
concrete next research targets, rather than conclusions of the present pilot.

## References

[1] Gao et al. (2023). PAL: Program-aided Language Models. Proceedings of ICML,
PMLR 202. https://proceedings.mlr.press/v202/gao23f.html

[2] Gupta, A., Prociuk, D., Russo, A., and Delaney, B. C. (2026). Automatic
Conversion of NICE Guidelines to an Executable Computational Model Using Large
Language Models. https://doi.org/10.1002/lrh2.70114

[3] Rajasekaran, A. Research implementation and evidence, coding-adventures,
PR 22124. https://github.com/adhithyan15/coding-adventures/pull/22124

[4] Rajasekaran, A. (2026). ADJ00: Adjudication framework, typed IR for
rule-based decisions on ambiguous input. Specification, coding-adventures.
https://github.com/adhithyan15/coding-adventures/blob/a29fc2868f8cb061cd6eb6fb3684c70d60f8423e/code/specs/ADJ00-adjudication-framework.md

## Appendix A. Recorded experiment figure

![Development and controlled fresh-test results](../evidence/layout-repair-v2/figures/results.png)

Figure 1. Actual development checkpoints and fresh synthetic test comparisons.
Eligibility follows complete training coverage. The test bars report separate
raw and CPU-grounded endpoints; full stratified values are provided above.

