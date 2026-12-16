# Changelog -- ADJ106 pharmacovigilance causality

## phase 0a (2026-12-16)

* Spec (README.md): question, arms, metrics, closed fact vocabulary, Naranjo and WHO-UMC
  rulebook design, the ADJ-vs-Python decision (Python reference evaluator; ADJ not run).
* `rulebook/naranjo.py`: Naranjo 10-item scoring (yes/no/don't-know, dk = 0), category
  banding, sound score interval, typed abstention (`no_subject`, `contradiction`,
  `key_fact_not_reported`), WHO-UMC operationalisation. `test_naranjo.py`: every category
  boundary, every item's table entry, abstention, interval soundness, determinism.
* `training/`: PHEE ingest (MIT; character -> byte offsets; role mapping; unmapped log;
  keyword-cue counts), fact-first template generator with independent re-derivation tests,
  Europe PMC fetcher and deterministic Naranjo-table extractor (total-verified), strict
  verifier with negative controls, dataset card, lesson on JATS `floats-group` tables.
