# Model-knowledge rulebooks for executable clinical review

## Purpose

Use the assistant's pretrained medical knowledge to AUTHOR candidate rulebooks,
not merely transcribe supplied quotations. Ship executable, inspectable knowledge
assets that doctors can correct without another reader-model training run. This
increment is adult antibiotic safety review, not general diagnosis or prescribing.

The original clinical-annotation packet concerns reader training. This deliverable
instead gives reviewers proposed clinical rules, explicit assumptions/exceptions,
test cases and CPU traces. No candidate rule prose or test fixture automatically
becomes extractor-training text. All rulebooks remain research candidates.

## Authoring and provenance

Freeze twelve assistant-authored clinical cards before execution. Record author
family, authoring request, original draft bytes/hash and the fact that precise
training-source citations and exact author-model weights are unavailable. The
claims originate in pretrained knowledge, not retrieved guidelines. Never invent
a guideline quotation or imply that exact draft-byte provenance is evidence of
clinical correctness.

Extend the typed rulebook compiler with optional per-source `source_trust`.
Model-draft supports must compile as `trust inferred`. Preserve legacy defaults
and bytes for old specifications without the new field; changed compiler pins
still require the historical software epoch for old records. Software-contract
citations and clinical warrants are separate. Later corroborating documents can
be retained without automatically promoting a draft to clinically approved.

## First clinical scope

Draft review flags for proposed antibiotics with established adult-case context:
TMP/SMX–methotrexate, clarithromycin–simvastatin, ciprofloxacin–tizanidine,
linezolid–sertraline, TMP/SMX–spironolactone, metronidazole–warfarin, azithromycin
with long-QT syndrome, nitrofurantoin with pyelonephritis, doxycycline in pregnancy,
levofloxacin with myasthenia gravis, amoxicillin with a reported amoxicillin allergy
and ceftriaxone with hepatic impairment and significant renal impairment. These are MODEL
PROPOSALS for review, not validated contraindications or complete clinical rules.

Specify literal patient experiencer and exact assertion/time qualifiers. Historical
allergy information remains relevant; historical transient risk or a family
member's condition must not silently become the patient's current condition.
Distinguish incomplete evidence, explicit negatives, uncertainty and questions.

An asked medication within this explicitly selected safety-screening task can
produce a **hypothetical** review flag using existing facts. It cannot assert
that the patient takes the drug. No finding of 'safe', complete rule coverage,
automatic treatment advice or numerical dose decision is emitted. The current
typed authoring interface remains positive Datalog over atoms.

## Execution, controls and reviewer work

Compile two namespaced six-card assets into shared local CAS using the existing
ADJ engine and resource-bounded supervisor. Every asset/case pins source, compiler
and native binaries. Freeze model-authored structural controls separately from
execution: positives, each missing premise, denied/uncertain/questioned inputs,
wrong experiencer/time and joint family-member substitutions. Such controls
verify declared behavior and engineering, not independent clinical validity.

Preserve complete local test records and publish reviewable representative traces
plus full input/expected/result summaries. Demonstrate shared-asset reuse and a
clearly labelled **deliberately seeded mutation** omitting historical-allergy
coverage. The regression must fail, and an immutable asset revision must restore
it using the same recorded interpretation with zero model calls. Never present
that mutation as a spontaneously discovered clinical error.

Run a live pinned local reader on an explicitly test-only shorthand question.
Retain prompt/schema, raw completion, producer, semantic/span comparison, ADJ,
native verification and replay. Use the actual completion without hand editing;
if extraction fails, retain it as a failure and keep CPU-only controls separate.
No tiny-reader accuracy improvement or frontier comparison is implied by this.

Give doctors twelve rule cards with exact trigger assumptions, exceptions to
check, source status, executable snippets, positive/negative examples and traces.
Provide independent blank accept/revise/reject/needs-evidence worksheets. Returned
reviews stay private; a checkbox does not authenticate qualifications or silently
approve an executable. A future accepted correction becomes a reviewed asset
revision with regression cases. Clinical guideline currency and patient-outcome
validation remain necessary before clinical deployment.
