# r04_linezolid_sertraline: Linezolid and sertraline

**MODEL DRAFT — clinical review pending.**

Proposed linezolid in an adult currently receiving sertraline warrants review of serotonin-toxicity risk and the urgency-specific management plan.

## Inputs and interpretation

Adult patient context; proposed `linezolid` with affirmed/certain/planned status, or a hypothetical medication-safety question.

Risk inputs (patient, affirmed, certain):

- `medication/sertraline` at `current` time.

A question generates a hypothetical flag; it does not assert administration. Missing/denied/uncertain/family findings are not active risk facts. No listed flag is not a finding of safety.

## What to review

Review current guidance on urgent versus elective use, monitoring and serotonergic medication management; do not encode a universal prohibition.

## Exceptions and limits

Urgent infection treatment may justify a supervised plan. This first card covers sertraline only and is not a complete serotonergic-interaction screen.

Adult status is explicit. Current concomitant medicines are represented; two future starts are outside this draft's interaction coverage. This interface performs no numerical dosing.

## Provenance and executed evidence

Authored from pretrained model knowledge. Exact training documents are unavailable. The CPU trace cites this saved card as **inferred**, not an authoritative guideline. No clinical source has been checked by this execution.

- [Positive input/interpretation](../checks/interactions/r04_linezolid_sertraline_positive/interpretation.json)
- [Positive CPU result](../checks/interactions/r04_linezolid_sertraline_positive/result.json)
- [Executed explanation](../checks/interactions/r04_linezolid_sertraline_positive/explanation.txt)
- [Explicit-negative CPU result](../checks/interactions/r04_linezolid_sertraline_p2_denied/result.json)
- [Package controls](../validation_interactions.json)

CAS asset: `c684632e32d9126443144556be27d3aee317676703dc500dd49aa4fa91f1afa6`. Structural tests passed: `True`. Test expectations are model-authored engineering controls, not independent medical gold.

Clinical decision: accept this bounded review flag / revise / reject / needs evidence. Please identify exact changes and a counterexample. Returned feedback is private and does not automatically change an executable.
