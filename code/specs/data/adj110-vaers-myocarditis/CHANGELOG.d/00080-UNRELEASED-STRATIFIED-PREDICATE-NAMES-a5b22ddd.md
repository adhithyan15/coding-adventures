## Predicate-level stratification (2026-12-22)

Adj-Lang now rejects a predicate cycle through `not`. `support/3` helped define
`mri_myo` and `alternative` while also sitting above a negation of each, so
those two derivations have predicates of their own (`mri_myo_finding`,
`alternative_finding`). Outputs and `support` facts are unchanged:
`rulebook/equivalence.py` gives the recorded `results/rulebook_equivalence.json`.

