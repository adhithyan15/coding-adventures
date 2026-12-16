# Changelog -- ADJ106 pharmacovigilance causality

## phase 0a hardening (security review follow-ups)

* `extract_real.answer_of`: linear `str.strip` instead of a quadratic regex; cells cut at 500
  characters before any regex (1 MB cell of dots now well under 1 s; tested).
* PMCIDs loaded from `index.json` (keys and values) are `PMC[0-9]{1,10}`-validated before any
  path or URL is built (`fetch_real.main`, `extract_real.main`).
* `common.xml_reject_reason`: UTF-16/32 BOMs, NUL bytes, non-`<` starts and (case-insensitive)
  `<!ENTITY` are rejected before parsing, in fetch, extract and verify; `RecursionError`
  from deep XML is a per-document failure.
* `reproduce.sh`: `curl --fail --proto '=https'`, HF revision and GitHub commit pinned,
  `sha256sum -c` before ingest (pins verified to reproduce the recorded hashes).
* `verify_dataset.py`: 8 MB line cap, 512 MB decompressed cap, clean failures for
  truncated/corrupt/non-UTF-8 files; real-record ids must equal `real_naranjo_stats.json`.
* `canon_tables.canonicalize` v2: author e-mail addresses -> `[email redacted]` (35 redactions;
  hashes in `training/DATASET.md`). Real tier re-extracted: still 107 documents, 618 facts.
* `assert`-based data guards replaced by `DataError`.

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
