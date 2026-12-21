# r03_cipro_tizanidine: Ciprofloxacin and tizanidine

**MODEL DRAFT — clinical review pending.**

Proposed ciprofloxacin in an adult currently receiving tizanidine warrants interaction review for increased tizanidine exposure, hypotension and sedation.

## Inputs and interpretation

Adult patient context; proposed `ciprofloxacin` with affirmed/certain/planned status, or a hypothetical medication-safety question.

Risk inputs (patient, affirmed, certain):

- `medication/tizanidine` at `current` time.

A question generates a hypothetical flag; it does not assert administration. Missing/denied/uncertain/family findings are not active risk facts. No listed flag is not a finding of safety.

## What to review

Check the current coadministration contraindication and whether the local formulary needs a blocking rather than informational workflow.

## Exceptions and limits

No automatic medication change is made, and this card does not generalize the interaction to every fluoroquinolone.

Adult status is explicit. Current concomitant medicines are represented; two future starts are outside this draft's interaction coverage. This interface performs no numerical dosing.

## Provenance and executed evidence

Authored from pretrained model knowledge. Exact training documents are unavailable. The CPU trace cites this saved card as **inferred**, not an authoritative guideline. No clinical source has been checked by this execution.

- [Positive input/interpretation](../checks/interactions/r03_cipro_tizanidine_positive/interpretation.json)
- [Positive CPU result](../checks/interactions/r03_cipro_tizanidine_positive/result.json)
- [Executed explanation](../checks/interactions/r03_cipro_tizanidine_positive/explanation.txt)
- [Explicit-negative CPU result](../checks/interactions/r03_cipro_tizanidine_p2_denied/result.json)
- [Package controls](../validation_interactions.json)

CAS asset: `c684632e32d9126443144556be27d3aee317676703dc500dd49aa4fa91f1afa6`. Structural tests passed: `True`. Test expectations are model-authored engineering controls, not independent medical gold.

Clinical decision: accept this bounded review flag / revise / reject / needs evidence. Please identify exact changes and a counterexample. Returned feedback is private and does not automatically change an executable.

## Separate source corroboration

A DailyMed product-label passage was located AFTER the model draft was frozen. It is not independent clinical adjudication or automatic trust promotion.

Concomitant administration with tizanidine is contraindicated [see Drug Interactions ( 7)].

Label: https://dailymed.nlm.nih.gov/dailymed/drugInfo.cfm?setid=acb03e72-ce94-58c5-e053-2a95a90a683a

[Saved source metadata](../corroboration/corroboration.json). Byte offsets in the saved excerpt do not index raw XML. Full raw XML is retained locally, not redistributed in this packet.

The displayed label paragraph normalizes whitespace for readability; the saved excerpt file preserves the recorded source bytes.
