# Changelog -- ADJ106 pharmacovigilance causality

## phase 2d: warm-start / low-weight silver fine-tune (2026-12-17)

* README section 13 (committed before any code or run; outcome and divergences in 13.9). Three pre-registered
  configurations, each a warm start from v2 with peak LR 2e-4, 1,500 steps and seed 0: C1 (2c's mix 12/10/4/6), C2
  (12/10/8/2) and C3 (C2 with silver layer-A `O` labels masked).
* `extractor/train_silver2.py`: imports `train_silver.py` and `adj106_core.py`, both unchanged. It adds the warm start
  (pinned v2 file and weights sha256, recorded), the configurations, `--init` / `--mix` / `--lr` / `--steps` overrides
  (recorded as not pre-registered), the C3 mask and a replay check. `extractor/select_2d.py` applies the
  pre-registered selection and stop rule. `extractor/reproduce_silver2.sh`. `extractor/test_silver2.py`: 20 tests.
* **Negative result.** No checkpoint of any configuration meets every validation guard rail; real item F1 is the one
  that fails (17 of 18 checkpoints). The best silver validation F1 is 0.070, against v2's 0.000. Under the stop rule:
  no test split scored, dev diagnostic skipped, no weights committed. The warm start keeps template and PHEE near v2,
  unlike 2c. v2 stays the extractor of record; recommendation: phase 4 proceeds with v2.
* 95 min of training on one pinned core; the 150-step replay of C1 is bit-identical. Results: `extractor/results/silver2/`.
  `arms/phase4_freeze.json` is untouched and verifies.

## phase 2c: real-narrative silver span labels (2026-12-17)

* README section 12 (spec committed first; divergences in 12.12). New tier `real_silver`: 84 CC BY Europe PMC case
  reports. The text is the article without tables; item values come from the authors' Naranjo table; spans are sentences
  quoted by a local Qwen3-8B Q4_K_M (Apache-2.0, sha-pinned, greedy) and accepted only on a byte-exact, single, non-table
  match. In total, 345 facts; 6.11 h of model time on 87 documents (+0.20 h smoke). Benchmark wall: PMCID, DOI, title
  and 8-gram near-duplicate (24 excluded).
* `training/silver/` (fetch, wall, prompts, runner, deterministic build, precision check, reproduce.sh);
  `verify_dataset.py` gains a fail-closed `real_silver` branch (re-derives every record from the pinned model output, and with
  `--silver-xml-dir` from the source XML); manifest pins the stats, model outputs and precision sample; 52 new tests.
* Silver precision (150-fact sample, cue classifier B): 78 confirmed, 64 silent, 8 contradicted.
* `extractor/train_silver.py`, `evaluate_silver.py`, `dev_diagnostic.py`, `reproduce_silver.sh`; results in
  `extractor/results/silver/`, weights `extractor/weights/silver/`. One run + bit-identical 150-step replay.
* **Negative result:** v2+silver is worse than v2 on every held-out tier. Template item F1 fell from 0.899 to 0.828,
  PHEE ae_mention from 0.550 to 0.411 and real item F1 from 0.815 to 0.667. Category answers did not improve: 0 of 17
  on real narrative-only and 0 of 15 on the silver slice. Dev diagnostic (once): abstentions 51 -> 50 of 52, dechallenge
  found 5 -> 21, temporal_sequence 4 -> 4. v2 remains the extractor of record.
* `arms/phase4_freeze.json` regenerated deliberately (`--force-new-freeze`): the only change is the hash of
  `training/common.py` (new tier name). Dev decisions re-scored byte-identical. Phase 4 stays on hold.
* Security review (fail closed): the benchmark wall refuses a missing / partial / unreadable cache and shingles
  documents without metadata; the verifier requires a whole recorded wall and checks the article XML's own DOI;
  `dev_diagnostic.py` pins `arms/devset.py` (sha256) and recomputes the split. 6 new tests. Data and results unchanged.

## phase 3 security-review fixes; phase 4 on hold (2026-12-16)

* **Decision (README 11.14): phase 4 is on hold.** On dev, v2 and v1 abstain on 51/52 cases, nearly all
  `key_fact_not_reported`. v2 finds `temporal_sequence` in only 4/52 real narratives, and no LLM arm beats
  the majority baseline. The one-shot test split waits until the extractor's recall on real narratives is
  fixed. The freeze will then be regenerated (`--force-new-freeze`) and verified.
* **MEDIUM: the freeze is enforced.**
  * `--expect-prompts` defaults to the bundle in `arms/prompts/FROZEN.json` (`llm_arms.frozen_bundle`) in
    `run_arms.py` and `score_dev.py`, and can no longer be skipped. `score_dev.load_runs` requires a bundle
    and reports the lines it leaves out.
  * `reproduce.sh` reads the bundle from `FROZEN.json` instead of recomputing it from the live prompts. It
    no longer writes the freeze.
  * `freeze.py` has `write` and `verify` subcommands. `write` refuses to overwrite an existing freeze
    without `--force-new-freeze`. `verify_freeze(path)` recomputes everything the freeze records and
    raises `FreezeMismatch` on any difference: prompts, chat formats, A prefix, schema_b, parse limits,
    decoding, model pins and (with `--model-dir`) GGUF bytes, every code and selector sha256, v2/v1
    weights (file and `.npz` parameter digest), train_meta, thresholds, v1 code (with `--v1-dir`), the dev
    results, and the freeze's own digest. Checks that cannot run are listed as not checked; the CLI exits 3
    unless `--allow-partial`. `freeze.py` is now itself among the frozen code files.
  * `llm_arms.sha256_file` hashes in 1 MiB chunks; a GGUF is no longer read whole into memory.
* **LOW: lone UTF-16 surrogates.** `parse.parse_b` refuses a quote with no UTF-8 encoding and returns
  `bad_quote:<key>`. `"\ud800"` / `"\udfff"` cases were added to the malformed and fuzz tests.
* **LOW: WORKDIR.** `reproduce.sh` makes WORKDIR absolute (`realpath -m`) before `cd`. It refuses a
  WORKDIR inside the repository (worktree top level or main checkout). `arms/.gitignore` covers `work/`,
  `runs_*.jsonl` and `records/`.
* **LOW: v1_dev.py shadowing.** `devset` is imported before v1's directory is put on `sys.path`. The script
  checks that `devset` came from `arms/` and that `pipeline` and `adj106_core` came from the v1 directory.
  The check is component-wise, not a string prefix.
* **INFO.**
  * `devset.py` reads `benchmark/canon.py` once, checks its sha256 against the manifest pin, then executes
    those same bytes.
  * `parse.strict_json` refuses numbers that overflow to infinity (`1e400`); the docstring now says so.
* Re-scoring the recorded dev outputs reproduces `phase3_dev_decisions.jsonl` byte for byte (sha256
  `8fa2c13a894210d8ac7259c08c760591caf8cb7e4fded0a077565fb276ae6fcf`). The code shas changed, so
  `phase4_freeze.json` was regenerated once with `--force-new-freeze`. No model was run and no test-split
  case was touched.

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

## phase 2b: extractor v2, two-layer tagger (2026-12-16)

* README section 10 (spec written first; divergences in 10.9). `adj106_core.py` gains two tagging layers on one
  encoder (layer A: item facts, 22 classes; layer B: other annotations, 15 classes). Gold is resolved per layer, so
  nested spans are no longer dropped across layers (template tier: 7,351 cross-layer drops in v1, 0 in v2). Loss is
  masked by what each tier annotates (template both layers, PHEE layer B only, real layer A only).
* Training reads and hashes the bytes it trains on; `train_meta.json` records every dataset file's sha256, the
  manifest's pins and sha256, checkpoint batch hashes, and the code sha256 at start and end (equal).
* One training run (4,500 steps, one pinned core) plus a bit-exact 150-step replay (`results/repro_replay.json`);
  two full runs were not made because the machine was shared. Step 4000 selected on validation only.
* Test (scored once): template item F1 0.875 -> 0.899, category coverage 0.480 -> 0.840 at selective accuracy
  0.917 -> 0.940, `no_subject` 60 -> 11; PHEE ae_mention F1 0.338 -> 0.550, drug_mention 0.292 -> 0.622; real item F1
  0.794 -> 0.815. Bars missed: template item F1 (0.8989 < 0.90) and PHEE ae_mention (0.550 < 0.60). See
  `extractor/FINDINGS.md`.
* `evaluate.py score` scores any records file; `v1_baseline.py` re-runs v1 from a v1 checkout on the same documents;
  `repro_check.py replay`; `reproduce.sh` rewritten for the v2 flow.
* v1 artefacts moved to `extractor/results/v1/` (FINDINGS_v1.md) and `extractor/weights/v1/`.

## Verifier follow-ups (LOW, round-2 reviews) (2026-12-16)

Record verifier (`extractor/verify_record.py`), each with a negative control (`negative_controls.py`) and unit tests:

* `numerics` values must be short (<= 200 characters) printable-ASCII strings of the known keys.
* Without `--train-meta` a replayed record exits **4** ("training not pinned") unless `--allow-unpinned-training`.
* `numerics` is known-excluded by design: with every anchor supplied the verdict line is exactly `VERIFIED`.
* `--json` prints exactly one JSON object (rows, verdict, exit code, fields not covered) and nothing else on stdout.
* `parse_json` refuses numbers that overflow to infinity (`1e400`) via `parse_float`.
* Thresholds must be exactly `{item, other}`, finite and not bool (`True` used to pass as 1).

Dataset verifier (`training/verify_dataset.py`), each review PoC a test (`test_round3_*` in `test_attribution.py`):

* **pocG** The data directory is closed: every file under `data/` must be `manifest.json` or a file the manifest pins
  (`files_sha256`, `aux_sha256`, `phrasebank_sha256`); hidden files count, symlinks and special files fail.
  `phee_stats.json` is now pinned in `aux_sha256` (`make_manifest.py`) and every aux file's bytes are checked.
* **pocI** Every `files_sha256` entry must be among the files checked (a deleted or omitted pinned file fails unless
  `--allow-subset`), and the real-id check runs whenever the manifest pins `real_naranjo.jsonl.gz`.
* **pocH** `verify_phee_source` and `verify_source` (`recomputation_problems`) compare `common.dumps` bytes, not
  Python `==`, so `1` / `1.0` / `true` look-alikes no longer pass.
* Tests that run the CLI on a single file now pass `--allow-subset` explicitly.
* Data: no data file changed except `data/manifest.json` (gains `aux_sha256["phee_stats.json"]`) and the regenerated
  `DATASET.md`.

## phase 2: extractor (2026-12-16)

* `extractor/`: pointer-only byte tagger (0.68 M parameters, trained on CPU), injected Extractor / DirectAnswerer
  interfaces, verifier gate, signed overrides, record + standalone `verify_record.py`, 36 negative controls,
  evaluation, correction-locality experiment, bit-exact replay of two full trainings, FINDINGS.md.
* README section 9 (spec written first; divergences in 9.9). Trained on the mined template tier.
## Verifier security review, round 2: regeneration, pinned containers, real metadata (2026-12-16)

Fixes for the round-2 review of the verifier. Each PoC (pocA-pocF) is a negative control: `test_round2_*` in
`test_attribution.py`, plus `test_real_search_metadata_comes_from_the_fetch_index_not_the_record` in
`test_verifier.py`.

* **Real search metadata is no longer read from the record (MEDIUM).** `verify_source` used to feed the
  record's own firstPublicationDate, pubType, title, doi and journal back into `extract_doc`, so a forged CC BY
  attribution or date always recomputed. It now loads `xml_dir/index.json` (validated as `extract_real.main`
  does, duplicate keys refused) and passes that entry. Offline, the five fields must equal a new per-PMCID pin,
  `provenance_metadata` in `data/real_naranjo_stats.json` (written by `extract_real.py`), and the date must be a
  `YYYY-MM-DD` before the cut-off. The stats file is itself pinned in `data/manifest.json` (`aux_sha256`).
  The old documented limit ("doi/title/journal/pubType not bound by the recompute") is removed.
* **Template records are regenerated (LOW).** Beside the byte-attribution scan, which stays as an independent
  check, every template record must be byte-identical (`common.dumps`) to `synth.build_one` re-run with the run
  pinned in the new `data/manifest.json` `template_run` (seed 106, n 3000, noise standard, hard rate 0.25,
  label noise 0; `make_manifest.py` reads it off the records and requires one run with indexes 0..n-1). This
  binds fact ids, the seed and op positions, likely / sparse, `meta.case` of records with no age or sex word, and
  float / bool look-alikes. Record ids must be unique across all files of a run.
* **Container smuggling (LOW).** Each data file must be the bytes `data/manifest.json` `files_sha256` pins under
  its name (new `--allow-unpinned-files` makes this a WARN, for test files). Gzip files must be one member as
  `gzip.GzipFile` writes it (no FEXTRA / FCOMMENT / FHCRC / reserved flags, FNAME only the file's own name, no
  second member or trailing bytes, CRC and length checked). Lines must be strict JSON (duplicate keys and
  NaN / Infinity refused) and exactly `common.dumps(record) + "\n"`.
* **A huge integer no longer aborts the run (LOW).** The plain `ValueError` from an integer over
  `sys.int_max_str_digits` fails its line (`json_value_error`).
* **Bank hashes are of the parsed bytes (INFO).** `Bank` now records `file_sha256` from the same bytes it parses
  (no check-then-use window), and `phrasebank/stats.json` is hashed and pinned too.
* Data: no data file changed (`template.jsonl.gz`, `real_naranjo.jsonl.gz` and the PHEE files are
  byte-identical; `extract_real.py` re-run reproduces `real_naranjo.jsonl.gz` exactly).
  `data/real_naranjo_stats.json` gains `provenance_metadata`: sha256
  `0bba24db49d4848acd3c331376b69a6d3c9f717d8a37430b629c9ec78ad29858` ->
  `cde1410c38d383ebdcd5931a519c1f35b59a385adb49a3a594c3c5f450a5ab38`. `data/manifest.json` gains
  `template_run`, `aux_sha256` and `phrasebank_sha256["stats.json"]`. `DATASET.md` "Byte attribution" gains
  rules 10 (regeneration) and 11 (container); `llm_synth/README.md` runs `make_manifest.py` before verifying.

## Verifier security review, round 1: closed schema, recomputed meta, gated tiers (2026-12-16)

Fixes for the round-1 security review of the byte-attribution verifier. The review's six PoCs
(free text and a rewritten gold in fields the scan did not read, PHEE-shaped forgeries, llm_synth prose,
inconsistent age / sex, unchecked real records, free-text `pair_id`) are now negative controls in
`test_attribution.py` (`test_round1_*`) and all fail.

* **Gold and meta are recomputed, never trusted.** `meta.gold` must equal `rulebook/naranjo.assess_naranjo` /
  `assess_who_umc` over the record's facts; under `--allow-label-noise`, `meta.gold_clean` is recomputed with
  the listed flips reversed. `split` and `id` are recomputed from seed and index. `meta.sampled_items` and
  `meta.contradiction` are recomputed from the item units; `likely` / `sparse` must be booleans.
* **Closed schema.** Exact key sets for the record, `meta`, `meta.noise`, each noise op, `provenance`, units,
  fills and facts; `provenance` values are the generator's constants. Unit `flags` and `meta.noise.ops` are
  recomputed from the replay (they were untraced log strings). `meta.pair_id` must always be a bank pair id.
* **One age, one sex.** The generator now writes `meta.case = {age, sex}`. Every AGE fill must carry that age,
  every SEX fill must be the generator's word for that sex and age (boy / girl exactly when age < 16), and a
  bank sentence the miner marked gendered (`entry.gender`) must match the sex.
* **Gated tiers.** `llm_synth` records fail unless `--allow-llm-synth`, which requires `--llm-specs` (exit 2
  otherwise); the summary prints a WARN and the count. A PHEE record not re-derived from its raw row (no
  `--phee-dir`) now FAILS unless `--allow-unchecked-phee`. Each record must be in its own tier's file
  (`record_not_in_its_tiers_file`, `phee_record_not_in_its_splits_file`). Real markers on a non-real tier fail.
* **Real records bound to the manifest without XML.** The id must be `real-<pmcid>`, the pmcid must be in
  `data/real_naranjo_stats.json`, and `sha256(text)` must equal both its canonical sha256 there and
  `provenance.canonical_text_sha256`. The real-id set check runs whenever a real record is seen, whatever the
  file name.
* **Bank integrity.** Each phrase-bank file's sha256 is checked against `data/manifest.json` before use.
* **Miner fix.** `phrasebank/mine.py` drops abbreviation full forms that start with a stopword
  (`ABBR_STOPWORDS`; e.g. "and albumin" -> ALB): 28 of 524 rows dropped, 496 remain; every other bank file is
  byte-identical. `abbreviations.jsonl.gz` sha256 `9972f12b7f404c1e9a44a2517c6e6f88d0550578c8d38537d6e95902d06df5ea` ->
  `469c4e34e2001bdb4d610f8ebecde259a66612a2e60ed2e27fd111f3e5ff7164`; `phrasebank/stats.json` updated
  (adds the drop count). `data/template.jsonl.gz` regenerated (seed 106): sha256
  `4a87219ff47f2260038a33e33f3ac1ce209745dff46994837e44c24dc4a6da8d` ->
  `85ac989c2c2a9b2244075f1da077a81e9414aa6706b50a60caa98631bf02968e`. The abbreviation list feeds the
  generator's shuffle, so 527 of 3000 texts changed; no gold and no label changed. `manifest.json` and
  `DATASET.md` regenerated.
* Documented commands now pass the right flags (`llm_synth/README.md`: `--allow-llm-synth --llm-specs`;
  `DATASET.md`: `--phee-dir` is no longer optional). Supersedes the previous entry's "Not closed by default"
  note.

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
