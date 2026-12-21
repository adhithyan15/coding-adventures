# r11_amox_allergy: Amoxicillin and reported amoxicillin allergy

**MODEL DRAFT — clinical review pending.**

Proposed amoxicillin in an adult with a reported current or historical amoxicillin allergy warrants verification of the allergy phenotype before administration.

## Inputs and interpretation

Adult patient context; proposed `amoxicillin` with affirmed/certain/planned status, or a hypothetical medication-safety question.

Risk inputs (patient, affirmed, certain):

- `allergy/amoxicillin` at `current, historical` time.

A question generates a hypothetical flag; it does not assert administration. Missing/denied/uncertain/family findings are not active risk facts. No listed flag is not a finding of safety.

## What to review

Review reaction details, severity, chronology, subsequent tolerance and any completed delabeling; historical allergy evidence must not disappear solely because it is historical.

## Exceptions and limits

A reported allergy is not proof of IgE-mediated allergy. This card does not impose a class-wide beta-lactam ban or replace an allergy evaluation.

Adult status is explicit. Current concomitant medicines are represented; two future starts are outside this draft's interaction coverage. This interface performs no numerical dosing.

## Provenance and executed evidence

Authored from pretrained model knowledge. Exact training documents are unavailable. The CPU trace cites this saved card as **inferred**, not an authoritative guideline. No clinical source has been checked by this execution.

- [Positive input/interpretation](../checks/precautions/r11_amox_allergy_positive/interpretation.json)
- [Positive CPU result](../checks/precautions/r11_amox_allergy_positive/result.json)
- [Executed explanation](../checks/precautions/r11_amox_allergy_positive/explanation.txt)
- [Explicit-negative CPU result](../checks/precautions/r11_amox_allergy_p2_denied/result.json)
- [Package controls](../validation_precautions.json)

CAS asset: `df53be8dab510df97774e2d7b9685b1bf06b644ca04ef999f9825a8b85572520`. Structural tests passed: `True`. Test expectations are model-authored engineering controls, not independent medical gold.

Clinical decision: accept this bounded review flag / revise / reject / needs evidence. Please identify exact changes and a counterexample. Returned feedback is private and does not automatically change an executable.
