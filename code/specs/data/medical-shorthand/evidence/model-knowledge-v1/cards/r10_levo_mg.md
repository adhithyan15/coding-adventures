# r10_levo_mg: Levofloxacin and myasthenia gravis

**MODEL DRAFT — clinical review pending.**

Proposed levofloxacin in an adult with established current myasthenia gravis warrants review for possible exacerbation of weakness.

## Inputs and interpretation

Adult patient context; proposed `levofloxacin` with affirmed/certain/planned status, or a hypothetical medication-safety question.

Risk inputs (patient, affirmed, certain):

- `condition/myasthenia_gravis` at `current` time.

A question generates a hypothetical flag; it does not assert administration. Missing/denied/uncertain/family findings are not active risk facts. No listed flag is not a finding of safety.

## What to review

Check the current boxed warning and local alternative-treatment or exceptional-use workflow.

## Exceptions and limits

This asset does not choose therapy or judge a patient&#x27;s respiratory status. It represents levofloxacin only, not the entire fluoroquinolone class.

Adult status is explicit. Current concomitant medicines are represented; two future starts are outside this draft's interaction coverage. This interface performs no numerical dosing.

## Provenance and executed evidence

Authored from pretrained model knowledge. Exact training documents are unavailable. The CPU trace cites this saved card as **inferred**, not an authoritative guideline. No clinical source has been checked by this execution.

- [Positive input/interpretation](../checks/precautions/r10_levo_mg_positive/interpretation.json)
- [Positive CPU result](../checks/precautions/r10_levo_mg_positive/result.json)
- [Executed explanation](../checks/precautions/r10_levo_mg_positive/explanation.txt)
- [Explicit-negative CPU result](../checks/precautions/r10_levo_mg_p2_denied/result.json)
- [Package controls](../validation_precautions.json)

CAS asset: `df53be8dab510df97774e2d7b9685b1bf06b644ca04ef999f9825a8b85572520`. Structural tests passed: `True`. Test expectations are model-authored engineering controls, not independent medical gold.

Clinical decision: accept this bounded review flag / revise / reject / needs evidence. Please identify exact changes and a counterexample. Returned feedback is private and does not automatically change an executable.
