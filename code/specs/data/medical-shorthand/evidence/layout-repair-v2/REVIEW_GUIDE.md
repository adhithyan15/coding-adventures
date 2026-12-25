# Reviewing layout repair and the medical audit trail

Start with [results](README.md), [development controls](validation/development-controls.json),
and the first twenty fresh grounded failures in [error analysis](validation/error-analysis.json).
The packet supplies actual predictions and computations for review; physicians
do not need to label a million examples or endorse the clinical rules.

Compare intended frames with both raw and CPU-grounded outputs. Check whether
the cited UTF-8 bytes support the observation/question and include the relevant
subject, timing, denial and uncertainty. Consider plausible alternative readings.
An observed negative result differs from denying that a test occurred. Valid
offsets and synthetic F1 do not establish medical truth.

The [matched-threshold comparison](validation/matched-threshold-regressions/report.json)
shows repair beyond calibration. The fresh test separates seen layouts from
novel compositions. Review raw original-grammar regressions too: grounding
repairs many value errors, so full-system accuracy is not neural accuracy alone.
The [step-20,000 snapshot](diagnostic-step20000/report.json) is explicitly
ineligible development evidence, not the selected model or another final test.

Inspect `native/metadata_current_fever`, `metadata_family_history`,
`conflicting_results`, `bacteremia` and `dependency`. Each retains actual source
events, interpretations, normalization, projections, CPU questions, programs,
outputs and CAS provenance. Compare `typed-followup` and `rule-revision` with
their parents. Supplied adult research profiles and typed answers are explicit
inputs; they were not inferred from the original prose.

Review extraction separately from medical rules. A clinician can identify
scope/state mistakes without endorsing infectious-disease recommendations.
Specialist review is still required for exclusions, dependencies, likelihood
ratios, coverage, dosing and guideline currency. Draft LRs are uncalibrated and
doses illustrative. Record corrections against exact event/CAS identities,
preserve old epochs, and cite a primary source for a clinical change.

For engineering review, inspect all 16 final raw/grounded prediction files under
`training/`, full-coverage receipts, inventories and unchanged executed producers.
Old holdouts are exposed regressions. Only new development selected parameters;
the new test was frozen before gradients. Shared synthetic language components,
58 concepts and 128-byte events constrain generalization.

The archive audit records cold replay from private extraction. The additional
socket-denied fresh inference case is `native/cold-bacteremia`, with subprocess
outputs in `validation/offline-inference/`. Cold replay uses stdlib and the exact
native binary hashes, with zero model calls and no neural dependencies. Warm
replays also make zero calls but may have neural libraries already loaded.
Socket denial does not establish full OS confinement.

Use the frozen runtime and `umask 077` private extraction, not Git checkout
permissions, for CAS operations. The training-kit README provides regeneration,
cache preparation, training and resume commands with distinct parent and cache
authority readers. Dependency admission remains blocked in issue #22306. This
workflow is not validated for patient-care decisions or compared to frontier models.
