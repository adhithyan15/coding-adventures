---
category: Testing & coverage
---

# Single-input negative controls miss errors caused by joins between equally mis-scoped findings

The first locally authored medical rulebook joined two conditions through the
same `$Subject` variable. Eight structural controls passed, including a case
where just one condition concerned the patient's mother. That case could not
join, so it concealed the real defect: when both conditions concerned the
mother, the rule produced a review flag for the patient.

Preserve the original proposal and failing execution. Add joint perturbations
alongside single-input controls for experiencer, time, polarity, uncertainty and
questions. Enforce the intended input scope through a typed CPU-filtered view,
stored and cited as a separate interface asset. The original rules can remain
unchanged while the corrected package passes all thirteen controls.

A passing quotation proof verifies what ran and what was quoted. It cannot
validate the intended applicability of a variable or the completeness of a
test suite. Derive controls from each join and its shared variables, and keep
clinical approval separate from these structural checks.
