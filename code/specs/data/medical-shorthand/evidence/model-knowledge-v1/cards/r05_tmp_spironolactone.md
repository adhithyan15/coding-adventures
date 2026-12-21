# r05_tmp_spironolactone: TMP/SMX and spironolactone

**MODEL DRAFT — clinical review pending.**

Proposed trimethoprim-sulfamethoxazole in an adult currently receiving spironolactone warrants review for hyperkalemia risk.

## Inputs and interpretation

Adult patient context; proposed `trimethoprim_sulfamethoxazole` with affirmed/certain/planned status, or a hypothetical medication-safety question.

Risk inputs (patient, affirmed, certain):

- `medication/spironolactone` at `current` time.

A question generates a hypothetical flag; it does not assert administration. Missing/denied/uncertain/family findings are not active risk facts. No listed flag is not a finding of safety.

## What to review

Assess age, kidney function, baseline potassium, other potassium-raising drugs and a monitoring or alternative-treatment plan.

## Exceptions and limits

The rule requests review rather than declaring a universal contraindication; it does not estimate potassium or represent all relevant interacting drugs.

Adult status is explicit. Current concomitant medicines are represented; two future starts are outside this draft's interaction coverage. This interface performs no numerical dosing.

## Provenance and executed evidence

Authored from pretrained model knowledge. Exact training documents are unavailable. The CPU trace cites this saved card as **inferred**, not an authoritative guideline. No clinical source has been checked by this execution.

- [Positive input/interpretation](../checks/interactions/r05_tmp_spironolactone_positive/interpretation.json)
- [Positive CPU result](../checks/interactions/r05_tmp_spironolactone_positive/result.json)
- [Executed explanation](../checks/interactions/r05_tmp_spironolactone_positive/explanation.txt)
- [Explicit-negative CPU result](../checks/interactions/r05_tmp_spironolactone_p2_denied/result.json)
- [Package controls](../validation_interactions.json)

CAS asset: `c684632e32d9126443144556be27d3aee317676703dc500dd49aa4fa91f1afa6`. Structural tests passed: `True`. Test expectations are model-authored engineering controls, not independent medical gold.

Clinical decision: accept this bounded review flag / revise / reject / needs evidence. Please identify exact changes and a counterexample. Returned feedback is private and does not automatically change an executable.
