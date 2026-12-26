# Draft rulebook for clinical confirmation

**Twelve model-authored clinical proposals. Unconfirmed research draft.**
Start with [REVIEW.md](REVIEW.md) and its twelve cards. Each card gives a claim,
exact input requirements, exceptions, questions for reviewers, positive/negative
CPU traces and source status. Use the independent blank reviewer CSVs for
accept/revise/reject/needs-evidence feedback. Feedback stays private and does not
automatically alter an executable or establish clinical approval.

This is the rulebook review packet, separate from the earlier reader-training
annotation exercise. Reviewers are checking proposed knowledge rather than
writing every rule from scratch. Clinical pharmacology/general medicine review
can help with interaction checks; indication/exception review benefits from
relevant specialty expertise. Review only the portions within your expertise.

## What runs

- Two installed CAS assets execute twelve adult antibiotic review cards.
- All **249 model-authored structural controls pass** on the real ADJ CPU engine.
  They exercise each missing premise, denied/uncertain/questioned inputs,
  experiencer/time changes and joint family substitutions. They are engineering
  controls, not independent clinical gold or a diagnostic accuracy result.
- A medication-safety question produces a hypothetical flag; it does not assert
  that a patient takes the drug. No output declares overall safety or prescribes.
- A deliberately seeded mutation removes historical-allergy coverage. The test
  fails, then an immutable asset revision restores the saved rules using the
  same interpretation and zero model calls. This is not presented as a new,
  spontaneously discovered model mistake.
- Old/corrected decisions replay exactly. Fresh socket-denied CPU replay imports
  no neural runtime. See [summary.json](summary.json).

## A readable example

Test-only shorthand: `adult; on MTX qwk; Bactrim?`

| Reference interpretation | Status |
|---|---|
| Adult patient | Affirmed current fact |
| Methotrexate use, with original weekly wording retained | Affirmed current medication fact |
| Question about TMP/SMX | Query; neither taking nor prescribed is asserted |

Given those reference inputs, CPU reasoning produces a **hypothetical TMP/SMX–
methotrexate review flag**. The [reference-case trace](reference-interpretation-case/explanation.txt)
is explicitly a manually specified test interpretation, not edited model output.

The first actual pinned Phi-4-mini 3.8B reader output is separately retained in
[live-question](live-question): it misclassified the two declarative clauses as
questions, obtaining only **one of three strict frames**. The engine correctly
abstained without established adult/current-medication facts. Byte-valid quotes
and exact replay did not make that extraction correct. Its glossary-equipped
prompt and raw completion are included. A second attempt with general clause-scope instructions also scored one of three; its unchanged output is retained in [live-question-retry](live-question-retry). No further prompt search was used to select a success. This does not demonstrate tiny-reader
accuracy, generalization or clinical deployment readiness.

## What the provenance means

The assistant authored [draft.jsonl](draft.jsonl) from pretrained knowledge.
Exact training documents and author-model backend weights are unavailable.
Rules cite the saved model cards as **inferred**, not authoritative guidelines.
Clinical assumptions are therefore inspectable and correctable without being
misrepresented as verified medical facts.

Separate [DailyMed corroboration](corroboration/corroboration.json) supplies
short product-label passages for two cards, retrieved after the draft was frozen.
Those citations do not automatically approve the rulebook. Source XML response
hashes, label metadata, excerpt transformations and source links are retained;
full XML bodies remain local. The other cards still require source checking.

## Reproduction and publication scope

Use `model_knowledge.app` and the selected ADJ binaries from the repository.
Case records pin exact compiler and binary identities; rebuilding a different
binary requires new execution records rather than silently replacing old pins.
The CPU build ran under source epoch `122cbcd2ef1b373dc63bfb653d788d05dd05d74b`.
Reader-adapter fixes are separately versioned. Source hashes are recorded in
the producers. All original case records remain local; this packet publishes
24 representative full control traces, every test input/expected outcome and
the full result summaries plus [case-record hashes](full-local-case-record-hashes.json).

An earlier CPU attempt was interrupted by the execution environment; its partial
records remain local. An earlier live driver had a nested-schema-key error before
model loading. Neither is counted as a completed clinical result. See
[RESULTS.json](RESULTS.json). No doctor review, frontier comparison or patient
outcome study has been completed. No model-authored prose in this packet is
automatically exported into extractor training.
