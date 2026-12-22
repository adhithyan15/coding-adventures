# r12_ctx_hepatorenal: Ceftriaxone with combined hepatic and renal impairment

**MODEL DRAFT — clinical review pending.**

Proposed ceftriaxone in an adult with hepatic impairment and significant renal impairment warrants dose review for the combined-impairment label restriction.

## Inputs and interpretation

Adult patient context; proposed `ceftriaxone` with affirmed/certain/planned status, or a hypothetical medication-safety question.

Risk inputs (patient, affirmed, certain):

- `condition/hepatic_impairment` at `current` time.
- `condition/significant_renal_impairment` at `current` time.

A question generates a hypothetical flag; it does not assert administration. Missing/denied/uncertain/family findings are not active risk facts. No listed flag is not a finding of safety.

## What to review

Check the current label, define these input categories and review the actual proposed daily dose; this atomic interface does not compute a numerical dose limit.

## Exceptions and limits

This card does not imply that either impairment alone has the same restriction, and does not derive kidney or liver function from laboratory values.

Adult status is explicit. Current concomitant medicines are represented; two future starts are outside this draft's interaction coverage. This interface performs no numerical dosing.

## Provenance and executed evidence

Authored from pretrained model knowledge. Exact training documents are unavailable. The CPU trace cites this saved card as **inferred**, not an authoritative guideline. No clinical source has been checked by this execution.

- [Positive input/interpretation](../checks/precautions/r12_ctx_hepatorenal_positive/interpretation.json)
- [Positive CPU result](../checks/precautions/r12_ctx_hepatorenal_positive/result.json)
- [Executed explanation](../checks/precautions/r12_ctx_hepatorenal_positive/explanation.txt)
- [Explicit-negative CPU result](../checks/precautions/r12_ctx_hepatorenal_p2_denied/result.json)
- [Package controls](../validation_precautions.json)

CAS asset: `df53be8dab510df97774e2d7b9685b1bf06b644ca04ef999f9825a8b85572520`. Structural tests passed: `True`. Test expectations are model-authored engineering controls, not independent medical gold.

Clinical decision: accept this bounded review flag / revise / reject / needs evidence. Please identify exact changes and a counterexample. Returned feedback is private and does not automatically change an executable.
