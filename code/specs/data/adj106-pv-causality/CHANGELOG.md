# Changelog -- ADJ106 pharmacovigilance causality

## phase 3: local open-weights LLM arms on the benchmark dev split (2026-12-16)

* README section 11 (written and committed before any benchmark case was run): arms, prompts frozen by
  sha256, decoding, context truncation rule, strict parsing, gate, metrics with intervals against the
  majority baseline, pilot-driven scope cuts, phase-4 freeze. Divergences in 11.13.
* `arms/devset.py`: the only reader of `benchmark/`; recomputes the split from the PMCID and drops every
  test entry before any per-case file is opened; re-checks XML, canonical-text and presentation hashes.
* `arms/llm_arms.py`, `arms/run_arms.py`: Qwen3-8B and Phi-4-mini (pinned GGUF, llama-cpp-python 0.3.16,
  cores 1-3, nice 10, 3 threads) in mode A (direct category by option log-probability) and mode B
  (grammar-constrained JSON of the ten Naranjo answers with verbatim quotes); resumable JSONL records with
  provenance; KV-prefix reuse (system prompt cached across cases, report shared by the two modes).
* `arms/parse.py`: strict, length-capped parser for untrusted model output; malformed -> abstention.
* `arms/score_dev.py`: recomputes every decision from recorded outputs through `QuoteJsonExtractor`, the
  gate and the rulebook; runs the v1 extractor (thresholds item 0.9 / other 0.2) on the same cases;
  Wilson and paired-bootstrap intervals. `arms/report.py` renders `arms/results/phase3_dev.md`.
* `arms/freeze.py` -> `arms/phase4_freeze.json`. No test-split case was run.
* `arms/test_arms.py`: split guard (spy reader, mislabelled manifest), strict parsing (malformed and fuzzed
  output never raises), quote verification through the real gate, prompt rendering and truncation.

## phase 2: extractor (2026-12-16)

* `extractor/`: pointer-only byte tagger (0.68 M parameters, trained on CPU), injected Extractor / DirectAnswerer
  interfaces, verifier gate, signed overrides, record + standalone `verify_record.py`, 36 negative controls,
  evaluation, correction-locality experiment, bit-exact replay of two full trainings, FINDINGS.md.
* README section 9 (spec written first; divergences in 9.9). Trained on the mined template tier.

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
