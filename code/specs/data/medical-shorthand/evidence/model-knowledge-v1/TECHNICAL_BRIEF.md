# A complementary research question: language interpretation plus executable knowledge

This prototype asks whether a local clinical language reader can be separated
from reusable, model-authored knowledge assets and deterministic CPU reasoning,
while preserving exact source-byte anchors, immutable decision records and
rule-scoped corrections. A strong author can propose knowledge during asset
development; deployment need not run that author or send patient data elsewhere.

The linked Science paper, [Sequential diagnosis with language models](https://doi.org/10.1126/science.aeh7930),
studies frontier language models in an interactive diagnostic setting, assessing
diagnostic accuracy and workup cost. That description is based on the published
abstract retrieved through Crossref; the publisher blocked full-text access in
this session. This brief does not claim a full-text methodological comparison.

Our current task is narrower: twelve adult antibiotic safety-review candidates,
two CAS assets and 249 passing structural controls. It does not solve sequential
diagnosis or demonstrate comparable accuracy. Model-origin rules are labelled
inferred; valid byte citations and verified execution do not establish clinical
truth. The compact-reader experiments remain weak, and the first glossary-guided
local-reader demonstration in this packet also exposes a semantic error.

The proposed contribution to test is the **separation of authoring, interpretation,
execution and correction**, with measurable local costs and independent clinical
validation. Changing a rulebook can change a saved case result without retraining
or rerunning the reader; the old result remains replayable. Broader cross-case
invalidation is not yet established.

Useful feedback would address:

1. Whether this decomposition provides meaningful auditability beyond existing
   tool-assisted frontier systems, and what baselines would test that fairly.
2. A clinically justified first task and held-out evaluation, including missing
   information, uncertainty, contraindication versus monitoring and important exceptions.
3. Metrics for correction cost, affected-result coverage, explanation faithfulness,
   source currency and failure localization alongside outcome accuracy.
4. How to evaluate future sequential information acquisition while keeping
   assumptions, query intent and installed knowledge versions explicit.

This is a draft for technical and clinical criticism, not a validated clinical
product. [The handoff](HANDOFF.md) links executable rule cards and retained evidence.

## Goal-directed questions: proposed next capability

For a requested conclusion, the CPU layer should return typed unresolved
obligations, with rule/fact dependencies and states such as not reported,
explicitly uncertain, contradictory, stale or outside scope. A local language
model can verbalize a question while preserving its requested fact, subject,
time and allowed answer type. Ground the returned answer in its original bytes,
then re-evaluate the goal and save the question policy/utterance/answer in the
replay record.

Question selection should consider alternative proof paths and avoid asking
about every missing premise, especially when a branch is already ruled out.
Missing information is not a negative finding. This general backward-planning
and prioritization mechanism is **not implemented in the current draft**;
existing clarification/unanswered-query reporting supplies only part of it.
