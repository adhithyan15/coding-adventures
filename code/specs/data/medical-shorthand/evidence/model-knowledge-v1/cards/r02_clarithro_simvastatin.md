# r02_clarithro_simvastatin: Clarithromycin and simvastatin

**MODEL DRAFT — clinical review pending.**

Proposed clarithromycin in an adult currently receiving simvastatin warrants interaction review for increased statin exposure and serious muscle toxicity.

## Inputs and interpretation

Adult patient context; proposed `clarithromycin` with affirmed/certain/planned status, or a hypothetical medication-safety question.

Risk inputs (patient, affirmed, certain):

- `medication/simvastatin` at `current` time.

A question generates a hypothetical flag; it does not assert administration. Missing/denied/uncertain/family findings are not active risk facts. No listed flag is not a finding of safety.

## What to review

Check the current product-label contraindication and appropriate temporary interruption or alternative-antibiotic workflow.

## Exceptions and limits

The asset does not choose an alternative, stop a statin, or infer the same restriction for every statin or macrolide.

Adult status is explicit. Current concomitant medicines are represented; two future starts are outside this draft's interaction coverage. This interface performs no numerical dosing.

## Provenance and executed evidence

Authored from pretrained model knowledge. Exact training documents are unavailable. The CPU trace cites this saved card as **inferred**, not an authoritative guideline. No clinical source has been checked by this execution.

- [Positive input/interpretation](../checks/interactions/r02_clarithro_simvastatin_positive/interpretation.json)
- [Positive CPU result](../checks/interactions/r02_clarithro_simvastatin_positive/result.json)
- [Executed explanation](../checks/interactions/r02_clarithro_simvastatin_positive/explanation.txt)
- [Explicit-negative CPU result](../checks/interactions/r02_clarithro_simvastatin_p2_denied/result.json)
- [Package controls](../validation_interactions.json)

CAS asset: `c684632e32d9126443144556be27d3aee317676703dc500dd49aa4fa91f1afa6`. Structural tests passed: `True`. Test expectations are model-authored engineering controls, not independent medical gold.

Clinical decision: accept this bounded review flag / revise / reject / needs evidence. Please identify exact changes and a counterexample. Returned feedback is private and does not automatically change an executable.

## Separate source corroboration

A DailyMed product-label passage was located AFTER the model draft was frozen. It is not independent clinical adjudication or automatic trust promotion.

Lomitapide, Lovastatin, Simvastatin: Clarithromycin may increase the exposure of these drugs by inhibition of CYP3A metabolism, thereby increasing the risk of toxicities from these drugs [See Contraindications (4.5)and Warnings and Precautions (5.4)]

Label: https://dailymed.nlm.nih.gov/dailymed/drugInfo.cfm?setid=dea5bd78-7f93-4bc4-a2e4-1b021f5fe098

[Saved source metadata](../corroboration/corroboration.json). Byte offsets in the saved excerpt do not index raw XML. Full raw XML is retained locally, not redistributed in this packet.

The displayed label paragraph normalizes whitespace for readability; the saved excerpt file preserves the recorded source bytes.
