# Changelog -- ADJ109 VAERS seriousness: cited facts, a regulatory rulebook, CPU

## phase 0: spec (2026-12-17)

* README: why (results at scale, scored by structured flags, no clinician needed), the
  pipeline (extractor -> facts with polarity, subject, timing -> seriousness rulebook ->
  serious / not serious / insufficient evidence with a derivation tree), 2019 feasibility
  counts, ADJ107's split, the fact vocabulary and rules, two rulebook implementations,
  labels (flags, verified and negative spans, answerable reports, the imperfect oracle),
  arms (A, A0, keyword K, B-direct, B-facts, M) with a rule ablation, metrics, freeze,
  phases, where clinicians come in, and expectations.
