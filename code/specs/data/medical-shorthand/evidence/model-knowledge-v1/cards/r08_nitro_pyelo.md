# r08_nitro_pyelo: Nitrofurantoin and pyelonephritis

**MODEL DRAFT — clinical review pending.**

Proposed nitrofurantoin in an adult with established current pyelonephritis warrants indication review because renal-parenchymal treatment requires appropriate tissue exposure.

## Inputs and interpretation

Adult patient context; proposed `nitrofurantoin` with affirmed/certain/planned status, or a hypothetical medication-safety question.

Risk inputs (patient, affirmed, certain):

- `condition/pyelonephritis` at `current` time.

A question generates a hypothetical flag; it does not assert administration. Missing/denied/uncertain/family findings are not active risk facts. No listed flag is not a finding of safety.

## What to review

Confirm the diagnosis/indication and current guidance on nitrofurantoin&#x27;s inadequate role for upper-tract infection.

## Exceptions and limits

A coexisting condition does not prove the proposed drug&#x27;s indication. This card requests clarification, does not diagnose pyelonephritis and does not select therapy.

Adult status is explicit. Current concomitant medicines are represented; two future starts are outside this draft's interaction coverage. This interface performs no numerical dosing.

## Provenance and executed evidence

Authored from pretrained model knowledge. Exact training documents are unavailable. The CPU trace cites this saved card as **inferred**, not an authoritative guideline. No clinical source has been checked by this execution.

- [Positive input/interpretation](../checks/precautions/r08_nitro_pyelo_positive/interpretation.json)
- [Positive CPU result](../checks/precautions/r08_nitro_pyelo_positive/result.json)
- [Executed explanation](../checks/precautions/r08_nitro_pyelo_positive/explanation.txt)
- [Explicit-negative CPU result](../checks/precautions/r08_nitro_pyelo_p2_denied/result.json)
- [Package controls](../validation_precautions.json)

CAS asset: `df53be8dab510df97774e2d7b9685b1bf06b644ca04ef999f9825a8b85572520`. Structural tests passed: `True`. Test expectations are model-authored engineering controls, not independent medical gold.

Clinical decision: accept this bounded review flag / revise / reject / needs evidence. Please identify exact changes and a counterexample. Returned feedback is private and does not automatically change an executable.
