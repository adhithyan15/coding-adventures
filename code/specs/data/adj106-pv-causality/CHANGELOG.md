# Changelog -- ADJ106 pharmacovigilance causality

## Verifier traces every template byte to the phrase bank, fail-closed (2026-12-16)

THE RULE (owner) needs evidence the verifier itself produces, not only the tests. `verify_dataset.py` now
replays every template record from the committed phrase bank and fails it unless every byte is a mined unit,
a declared slot value or listed glue. Designed against the five bypasses the ADJ105 security reviews found.

* `verify_dataset.scan_template_record` (spec: `DATASET.md`, "Byte attribution"): units must tile the text with
  one listed separator (space / newline; `templates.GLUE_SEPARATORS`) between neighbours; each `bank_id` must be
  in the bank table of the unit's own kind; fills must match the pattern's slots one to one and be declared bank
  values of the slot's type (`fill_problem`: mined drug-event pairs for DRUG/AE/CDRUG tied to `meta.pair_id`,
  value rows of the right slot and shape, AGE with a sampled age 2-89 in place of the number, SEX words of the
  replaced kind); each logged edit must be one `noise.py` can make (`noise.edit_problem`), inside one mined-text
  piece, never overlapping an earlier edit, within the per-record maxima `noise.RECORD_EDIT_LIMITS`; the unit's
  bytes must equal `render.layout` of the bank pattern with the edits replayed; the unit's facts are derived from
  the bank entry and must all be present with exact predicate, polarity, value, attrs, args and byte span, and
  every record fact must belong to exactly one unit; `meta.noise.edited_items` must equal the replayed pre-edit
  item quotes. Label noise fails unless `--allow-label-noise`.
* Fail-closed dispatch: tiers outside the four fail; `template` is scanned, `llm_synth` (or any `ls-` id) gets
  `ls_checks`, `real_naranjo` gets a shape check plus source re-derivation, `phee` gets a shape check plus, with
  the new `--phee-dir`, a re-run of `ingest_phee.convert_record` on the hash-pinned raw row. Template markers on
  a non-template tier fail. A real record not checked against its source XML now **fails** unless
  `--allow-unchecked-real`. New `--bank-dir`.
* Provenance added by the generator (`render.assemble`): per unit `edits` (`op`, `at`, `before`, `after`) and
  `facts` (fact ids in render order); a CDRUG fill records its mined pair id (was the placeholder `cdrug`); a
  SEX fill must be a mined value (placeholder `sex-word` removed; it never occurred). `render.layout` is the
  single (pattern, fills) -> pieces step shared by `make_unit` and the verifier; `render.edit_piece` logs edits.
* Generator fix: `noise.py` used to re-typo an already-typo'd word (`drugs` -> `drjgs` -> `drrjgs`); 45 of the
  3000 seed-106 records had such chains. Typos and abbreviations now skip words that are not whole in the unit or
  that overlap an earlier edit. `data/template.jsonl.gz` regenerated (seed 106): those 45 records' text changed,
  the other 2955 are byte-identical; labels, fact counts and gold are unchanged. sha256
  `d910a224a863b96f7309bda592cfbfd6ce53554419dc2641abbdd796280a6cbf` ->
  `4a87219ff47f2260038a33e33f3ac1ce209745dff46994837e44c24dc4a6da8d`; `data/manifest.json` and `DATASET.md` regenerated.
* New `test_attribution.py`: negative controls for each bypass (forged whole-sentence edit, edits on fills, chained
  and part-word typos, edit limits, tier relabelling, PHEE source, dropped / added / relabelled / moved labels,
  kind flip, label noise, unchecked real records), slot forgery (free text, unknown ids, wrong slot type, wrong
  shape, impossible age, wrong sex word, another pair) and glue forgery (words as glue, a free-standing full stop,
  appended or hidden text). `test_phrasebank.py` also runs the verifier over every committed record.
* Not closed by default: PHEE records are re-derived from the raw rows only with `--phee-dir` (WARN otherwise);
  log strings nobody trains on (`meta.noise.ops`, unit `flags`) are not traced. `reproduce.sh` now passes `--phee-dir`.

## Mined phrase banks; local-only renderer; noise injection (2026-12-16)

Driven by the repo owner's rule: every natural-language sentence in a training set comes from licensed real
text, an open-weights model whose licence permits training on its outputs, or the owner. Claude-written prose
is not training text (a Claude-render attempt was blocked by Anthropic's terms classifier, stop reason
`reasoning_extraction`).

* Removed: the 70 hand-written Naranjo phrasings (`templates.py`), the 173 hand-written drug-event pairs,
  the hand-written `dryrun/` outputs, and the Claude renderer path ("owner approved Claude data" wording withdrawn).
* New `training/phrasebank/`: `mine.py` (deterministic miner with per-pattern provenance), `cues.py`
  (classifier A), `fetch_multicare.py` (CC BY / CC BY-SA MultiCaRe cases, pinned revisions),
  `make_exclusions.py` + `exclusions.json` (ADJ106 and ADJ105 benchmark PMCIDs, frozen from branch commits),
  `bank.py`, `textutil.py`. Mined data is in `training/data/phrasebank/`.
* `synth.py` / `render.py` / `templates.py` rewritten: select, slot-fill, order and perturb mined sentences only;
  hand-written glue is a space, a newline and a full stop. Spans are derived from pieces, so every edit recomputes them.
* New `noise.py`: typos, defined abbreviations, missing punctuation, mined distractors, reordering, duplicate
  sentences, hard negation/hedge traps; `--noise`, `--hard-rate`, and an off-by-default `--label-noise RATE`.
* `claude_synth` renamed `llm_synth`: local renderer only (`llm.py`, `render_local.py`; Qwen3-8B Apache-2.0,
  Phi-4-mini MIT; not run), `ls_checks.py` refuses any renderer outside `llm.ALLOWED_RENDERERS`; ids `ls-`;
  pairs and literals mined; `fixtures.py` program-generated test doubles replace the dry run.
* New tests: `test_phrasebank.py` (provenance scan of every training-tier file, exclusions, licences, classifier
  agreement), `test_synth.py` rewritten (independent label re-derivation, noise invariants, label noise).
* `DATASET.md` regenerated; the template tier is regenerated (new hashes in `data/manifest.json`).
* Known losses: thin item banks (placebo, dose-response, rechallenge-negative, ...), no negated links,
  no `no_subject` generation, template records are incoherent across sentences.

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
