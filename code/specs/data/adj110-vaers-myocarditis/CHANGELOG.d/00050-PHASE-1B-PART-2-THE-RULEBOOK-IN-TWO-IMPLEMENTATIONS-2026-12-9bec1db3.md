## phase 1b, part 2: the rulebook in two implementations (2026-12-18)

* Spec first (README 6.4a, committed before the code). One addition with the code: the
  exact condition for `upgrade_blocked(troponin_limit_unknown)`.
* New `rulebook/schema.py`: the ADJ110 graph schema (README 5), checked by the PG-1
  verifier.
* New `rulebook/compare.py`: the comparison stage.
  * It turns each `limit_of` edge between quantities in the same unit into a
    `cmp(Doc, Value, Limit, gt|eq|lt)` fact.
  * The comparison is exact, in `Decimal`, and accepts only a `Verified` graph.
  * Adj-Lang rule bodies cannot compare yet (issue #21937).
* New `rulebook/myocarditis.py` (the Python reference) and `rulebook/myocarditis.adj`
  (the Adj-Lang rulebook). They give the same outputs and the same support sets for:
  * myocarditis: 9 ordered rows, with typed abstention only where the missing piece
    could change case / not a case;
  * pericarditis: two or more distinct criteria;
  * myopericarditis;
  * `upgrade_blocked`.
* New `rulebook/equivalence.py`, with three suites:
  * singles: every mention type × polarity × modality × subject × age band;
  * every troponin structure;
  * seeded random combinations.
  The negative control removes `pleuritic_pain` from the pericarditis chest criterion.
* `rulebook/test_rulebook.py`: 19 tests on hand-built cases, the comparison stage,
  answer parsing and the suites. 93% line coverage; the uncovered lines are the CLI
  driver, which the full run exercises.
* `results/rulebook_equivalence.json`: 23,006 of 23,006 cases agree (singles 2,646, troponin 360,
  random 20,000), on outputs and support sets. Every one of the 9 myocarditis outputs
  occurs. The negative control gives 604 mismatches. `lower_cmp` now checks its
  document atom, after the security review.

