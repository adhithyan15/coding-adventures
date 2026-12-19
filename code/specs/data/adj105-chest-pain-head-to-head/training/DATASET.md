# ADJ105 phase 1 -- training set card

Status: **phase 1b, small.**  The template tier is now built only from sentences mined from
CC BY / CC BY-SA case reports (see THE RULE below); the phase-1 Claude-written template tier is
retired and the paraphrase tier that was derived from it is excluded from assembly.  The real tier
is small because of CPU time, not by design.  Numbers below are exact for the files whose hashes
are in `dataset_manifest.json`.

## What is in it

| Tier | Examples | Facts | Text comes from | Labels come from | Model involved |
|---|---|---|---|---|---|
| `template` | 3,000 (2,853 train / 147 dev) | 15,051 | whole sentences mined from 308 CC BY / CC BY-SA case reports, joined by a space or newline | both mining classifiers, copied with the sentence; byte ranges derived by construction | none |
| `real` | 14 (13 train / 1 dev) of 16 labelled | 28 | phase 0's canonical text of the report | two-teacher agreement on verified quotes | Qwen3-8B and Phi-4-mini |
| `paraphrase` | **excluded** (15 on disk) | 77 | Qwen3-8B rewrites of phase-1 template records | -- | Qwen3-8B writes; Phi-4-mini checks |

The paraphrase tier is excluded because its prompt quoted the retired Claude-written wording of each
fact ("Existing wording: ...") and many of its quotes copy that wording verbatim; it stays in
`data/para.jsonl` for the record and must be regenerated from the mined tier before it is re-admitted
(`assemble.EXCLUDED_TIERS`, `dataset_manifest.json` `excluded_tiers`); `verify_dataset.py` fails its records
(tier not allowed) and `assemble.py` drops them.

Targets were 2,000-5,000 template examples (met).  The real tier is 16 documents out of a
543-document pool.  At about 3.5 min (A) + 2 min (B) per document on a shared 2-thread CPU,
labelling the whole pool would take roughly 50 hours.

Every example is `{id, tier, text, text_sha256, canonicalizer, facts[], meta, provenance}`.
A fact is `{predicate, polarity, quote, byte_start, byte_end}` (UTF-8 byte offsets into
`text`, half-open), plus `source_section` / `contradiction_group` where relevant.
`predicate` is one of the 29 rulebook predicates in `schema.json` or `unmapped`;
`polarity` is `present`, `negated`, or `pending` (only with `unmapped`).
`verify_dataset.py` re-checks every byte range and vocabulary entry with no model.

## THE RULE (repo owner, 2026-12-16)

Every natural-language sentence or phrase in a training set must come from one of: (a) licensed
real text (CC BY / CC BY-SA case reports); (b) a permissive open-weights model run locally
(Qwen3-8B, Apache-2.0; Phi-4-mini, MIT); or (c) the repo owner.  **Claude-written prose must not
become training text.**  Claude may write code (miners, combiners, noise injection, verifiers),
but not a sentence, phrase, clause or filler word bank.  The only hand-written glue allowed is
whitespace, newline, full stop, a/an agreement and capitalisation.

The phase-1 template tier broke this rule: `templates.py` held ~230 Claude-written phrasings
(`PRESENT`, `NEGATED`, `UNMAPPED_*`, `FILLER`) and `synth.py` added Claude-written openers and
layout headings ("presenting to the ED with chest pain.", "TRIAGE NOTE (RN):", "CC: chest pain").
Phase 1b (below) replaces all of it with sentences mined from the training pool.

## Phase 1b spec: mined phrase banks (written before the code)

**Input.**  The phase-0 training pool only: `TRAIN_POOL.json` (543 PMC case reports first
published before 2026-07-01) and the cached Europe PMC JATS XML of those PMCIDs.  The XML is
untrusted: a PMCID must match `PMC[0-9]{1,10}` before it touches a path; a file over 8 MiB, a
UTF-16/32 byte-order mark, a NUL byte, a document that does not start with `<`, or any
`<!ENTITY` is refused before parsing; every regular expression has bounded repetition.  An XML
file in the cache whose PMCID is not in the pool is not read (it is logged).

**Licence, per article.**  The article's own `<license>` element (URL or wording) must say CC BY
or CC BY-SA, *and* the pool's licence field must agree; anything NC/ND or unknown is skipped.
Every bank entry records its PMCID, DOI, licence, the byte span of the sentence in phase 0's
canonical text, and the sentence's sha256.

**Exclusions** (`phrasebank/exclusions.json`, made by `phrasebank/make_exclusions.py`, counted
in `stats.json`): every PMCID named in this benchmark's `MANIFEST.json` and `cases_open/`
(sha256 of the manifest recorded); any document first published on or after 2026-07-01; and
every document the real tier labelled (train *and* dev), so no real-tier text, and in
particular no real-tier dev text, reaches the template tier.

**What is read.**  Phase 0's canonical text (`canon.canonicalize`), sections whose heading names
the case presentation (case / history / examination / investigations / findings / admission ...)
and not the discussion, diagnosis or literature.  Sentences are cut by a bounded splitter and
kept only if they are 4-45 words, start with a capital or digit, end with a full stop, and carry
no citation, figure/table reference, bracket, URL, e-mail, year, or diagnosis / outcome / imaging
/ treatment word (a presentation note must not contain the answer).

**Labels.**  Two classifiers written for this task, by different mechanisms:
* A, `phrasebank/cues.py`: a regular-expression cue grammar that returns each fact as a
  character span (negated spans run from the negation cue to the end of the item), or a reason
  to refuse the sentence; any chest-pain concept word left outside a labelled span refuses it;
* B, `phrasebank/concepts.py`: token sequences plus a NegEx-style window; returns the set of
  `(predicate, polarity)` with no spans.
A sentence is kept only when A's set of rulebook `(predicate, polarity)` equals B's.  `unmapped`
facts (ages 40-55, a former smoker, a denied non-rulebook item, a pending result) come from A
only; B confirms that no rulebook fact is hiding in them.  Everything refused is counted by
reason, never guessed.

**Banks** (`data/phrasebank/*.jsonl.gz`, gzip with mtime 0, stable ids):
* `fact_sentences` -- sentences with at least one fact: text, facts with character spans, gender
  (from the sentence's own pronouns / sex word), source block, rule ids;
* `traps` -- sentences that name a test (ECG, troponin) with no result: no fact;
* `distractors` -- sentences with no chest-pain concept, no negation, no pending word: no fact;
* `headers` -- section headings that at least 3 pool documents use;
* `abbreviations` -- "full form (ABBR)" pairs that at least 2 pool documents define.
Near-duplicates (token Jaccard >= 0.8) are dropped.  **There are no slots:** the age, sex and
numbers of a sentence are those its authors wrote; the generator picks sentences whose stated age
falls in the archetype's range and whose pronouns agree, so no digit or word is substituted.

**Generation.**  `synth.py` keeps the archetype / fact-set sampler (numbers are code), then
*realises* the target with mined sentences whose facts are a subset of what is still unrealised
(a fact no bank sentence can carry is dropped from the record and counted), in one of three
layouts: running text, mined section headings each followed by a newline, or one sentence per
line.  Contradictions put a sentence and a sentence of opposite polarity for the same predicate
in two different headed sections; both are labelled, `source_section` is `section_1` /
`section_2` and they share a `contradiction_group`.  Noise as in ADJ106 (`noise.py`): typos inside
mined words, mined abbreviations, a dropped full stop or comma, mined distractor and trap
sentences, reordered sentences, a labelled duplicate.  Spans are derived from pieces after every
edit; the clean span text of an edited fact is kept in `meta.noise.edited`.

**Glue.**  The only bytes not copied from a bank entry are listed in `templates.GLUE`: a space,
a newline, and a sentence-final full stop.  Capitalising a mined sentence's first letter and
a/an agreement are the only other edits (none is needed when sentences are used whole).

**Checks.**  `verify_dataset.py` and `test_phrasebank.py` re-derive every label from the bank
entry it came from, attribute every byte of every template record to a bank entry or to glue,
check licences, exclusions and both classifiers on every stored bank entry, scan the generated
tier for the retired phase-1 phrasings (stored as a test fixture, not as training data), and hold
negative controls for each check.  A (predicate, polarity) with fewer than 3 mined sentences is
reported as thin; one with none is reported as uncovered and never invented.

## Label vocabulary

`schema.json` is generated by `make_schema.py` from `code/specs/data/adj48/rulebook.adj`
(sha256 recorded).  `denied(ecg_acute_st_changes)` is a rulebook predicate: "no acute ST
changes" is `present` on it, not `negated`.

Design decisions the rulebook owner should review:

* **Chest-wall tenderness / "reproducible by palpation" is `precipitator(positional)`**
  (generator v2).  This follows ADJ48's own gold mapping (vignette 03) and the rulebook's
  note that positional pain "is often MSK".  Generator v1 labelled it `unmapped`; v1
  templates (sha256 `521d8971bb2f73f06d789af8a2d5d7fc43a7f2bc0f3a7e0ac804ea8a43c6e92c`, no longer produced) are superseded.  **OWNER DECISION PENDING
  REVIEW:** if the owner prefers `unmapped`, change the mapping in the classifiers.  Moot for
  phase 1b's template tier: no mined sentence carries a positional / palpation fact.
  Consequences: the 2 paraphrases that carried a v1 `unmapped` palpation fact were dropped
  (`data/para_convention_drops.json`); the real tier is unaffected (teachers were not
  told either way, and no agreed real fact is a palpation statement).
* **Ages 40-55 are `unmapped`** (the rulebook has no predicate there).
* **`pending` items are `unmapped`**, so they contribute nothing to the rulebook (abstention).

## Synthetic tier: how labels stay exact (generator `adj105-synth-v3`)

**Mining** (`phrasebank/mine.py`, about 10 s, no model).  Of the 543 pool documents, 183 were
refused because the pool licence is NC/ND, 1 because the article's own `<license>` element did not
say CC BY / CC BY-SA, and 16 because the real tier labelled them; no benchmark PMCID is in the
pool (it was checked anyway).  343 documents were read and 308 contributed at least one entry.
Every pool record must carry `xml_sha256` and `canonical_text_sha256` (all do); a document that
fails to parse is skipped and counted (none did).  The article's licence is read from the parsed
`<license>` elements, not by a regular expression over the raw bytes.
One cached XML whose PMCID is not in the pool (`PMC12591343`) was not read.
Largest refusal reasons, per sentence (`data/phrasebank/stats.json` `log` has all of them):
not in a case-presentation section 21,053; hospital course or outcome 2,159; classifier A found an
outcome or diagnosis word 1,706; distractor names a treatment, result, anatomy or the authors 791;
proper noun 680; rare acronym 525; length 405; bad token 394; residual negation 340; distractor
beyond the opening of its section 260; residual vitals word 181; generic chest-pain mention 174;
year 157; calendar date 17.  The proper-noun test covers the first word too: a sentence-initial
word passes only if at least 5 documents use it in lower case or open a sentence with it
("Additionally" passes, "John" or "Massachusetts" would not); a word with a capital inside
("McDonald", "O'Brien", "DeBakey", the brand "MenoMaster") passes only if 5 documents use it.
Dates are refused in words ("March 3") and in numbers ("3/14", "on 3/14", "12/03/2024"; scores
such as "8/10" and blood pressures such as "90/60" are not dates).

Bank sizes: **752 fact sentences, 4 traps, 186 distractors, 8 headers, 230 abbreviations**
(63 fact sentences had a figure/table pointer such as "(Figure 1)" deleted; the row keeps the
original and deleted ranges, and its sha256 is of the original sentence).

**Coverage** (mined sentences carrying each rulebook cell; `stats.json` `coverage`):

| cell | present | negated |
|---|---|---|
| diaphoresis | 34 | 8 |
| dyspnea | 81 | 10 |
| nausea_vomiting | 43 | 6 |
| troponin_dynamic_rise | 3 | **0** |
| troponin_elevated_static | 14 | 5 |
| troponin_undetectable_serial | *2* | -- |
| age_over_55 / age_under_40 / ages 40-55 (`unmapped`) | 67 / 28 / 34 | -- |
| denied(ecg_acute_st_changes) | 10 | -- |
| new_q_waves | 6 | *1* |
| new_st_depression | 17 | *1* |
| new_st_elevation | 57 | 3 |
| new_t_wave_inversion | 14 | **0** |
| diabetes | 18 | 7 |
| family_history_cad | *1* | 8 |
| hypertension | 43 | 7 |
| prior_mi | *1* | **0** |
| smoker | 29 | 14 |
| former smoker (`unmapped`) | 6 | -- |
| exertional | 11 | 4 |
| rest | 12 | *2* |
| positional | **0** | **0** |
| pleuritic | *2* | **0** |
| pressure_like | 40 | *1* |
| radiates_both_arms | *1* | **0** |
| radiates_left_arm | 9 | **0** |
| sharp | *2* | **0** |
| hypotension_with_chest_pain | 16 | **0** |
| tachycardia | 40 | **0** |
| within_normal_limits | 39 | -- |
| `unmapped` negated items | -- | 426 |
| `unmapped` pending | 0 | -- |

**Bold 0 = uncovered**: no mined sentence, so the cell is never generated and nothing was
invented for it.  *Italic = thin* (1 or 2 sentences): not generated either (see divergences).
`--` marks cells the rulebook / phase-1 generator never asked for.  `pending` statements ("results
awaited") and positional / chest-wall pain do not survive the presentation-section and
outcome-word filters in this pool.

**Generation** (`synth.py`, `render.py`, `noise.py`).  The archetype sampler and naive-posterior
strata are unchanged (numbers are code, not text).  A record is *realised* by picking whole bank
sentences whose mapped facts are a subset of what is still unrealised, with the archetype's age
bucket and the record's sex (from pronouns / sex words); a sentence that would add a mapped fact
outside the target is never used.  Negated `unmapped` items may ride along.  The only present
`unmapped` labels are ages 40-55 ("48-year-old", 619) and former smoking ("ex-smoker", 22); the
phase-1 "other" present items (GERD, anxiety, recent trauma ...) have no labelled mined source, so
those archetype slots are filled by unlabelled distractor sentences instead.  Contradictions are realised first and
cancelled unless both sides are realisable.  Layouts: running text (1,376), one sentence per line
(736), mined headings each followed by a newline (709), and contradiction notes with two mined
presentation headings (179; vitals 109, polarity flip 53, precipitator 17).  Each record is a list
of units (bank sentence, mined heading, or glue); spans are derived from the units, so a label is
the bank's own label of the sentence it sits in.

Noise (`standard` profile, ADJ106-style): typo inside a mined word of >= 5 letters, never the first
letter, in a whole word (1,170 operations); a mined abbreviation replaces its full form (588); a
full stop dropped or ", " made " " (1,372); mined distractor or trap sentences added (1,593); two
adjacent sentences swapped (588); a labelled duplicate sentence (348).  No edit touches text an
earlier edit wrote, and a record gets at most 2 typos, 1 abbreviation, 1 dropped full stop and 1
dropped comma.  Every edit is logged per unit
(`flags.edits`: op, position, before, after) and replays exactly; the clean text of an edited fact
is in `meta.noise.edited`.  The verifier does not trust the log: each edit must be one `noise.py`
can make (`noise.edit_problem`: a one-letter slip in one whole word of 5+ letters, a bank
abbreviation for its own full form, a dropped final full stop or a ", " made " "), never on text an
earlier edit wrote (four valid slips would otherwise turn "without" into "with"), and no more of
each kind per record than the generator makes (`noise.RECORD_EDIT_LIMITS`).

Result (seed 105): 3,000 records of 3,081 attempted (80 realised no fact, 1 duplicate text);
15,051 facts; 823 distinct bank units used.  Strata: `<0.05` 448, `0.05-0.15` 1,130,
`0.15-0.40` 652, `0.40-0.80` 326, `>=0.80` 444.  Per-cell label counts: `dataset_manifest.json`;
what each archetype asked for and could not get: `data/templates_stats.json`
(`unrealised_by_cell`, e.g. `denied(ecg_acute_st_changes)` 1,375 times, because 10 sentences
under a 40-use cap cannot carry 3,000 records).

**Checks.**  `verify_dataset.py` attributes every byte of every template record to a bank unit
or to listed glue (space, newline), replays every logged edit after checking it is an edit
`noise.py` can make, requires every fact of each unit's bank entry to be labelled exactly once
(headers, traps and distractors carry none) with the bank's predicate, polarity and span (carried
through the edits), and fails closed: a tier other than "template" / "real" fails, and every
non-real record is scanned whatever its id says.  A tier-"real" record needs a valid PMCID and
canonical-text sha256 and no template marker, and fails unless it was checked against phase 0's
canonical text (`--xml-dir`; `--allow-unchecked-real` downgrades that to a warning).
`assemble.py` applies the same checks, takes "template" only from the templates file and "real"
only from `real.jsonl`, drops excluded or unknown tiers, and re-checks real records (`--xml-dir`; without it they are dropped unless `--allow-unchecked-real`)
against the canonical text; `test_phrasebank.py` re-runs both classifiers on every
bank entry, checks licences, exclusions and stored hashes, scans for the retired phase-1
phrasings (`test_fixtures/retired_phase1_phrasings.json`, a fixture marked not-training-data),
and holds a negative control for each check; with `ADJ105_XML_DIR` set it re-mines the pool and
compares byte for byte.  `test_synth.py` re-derives labels from the sentence text with both
classifiers and regenerates the committed template file byte for byte.

**Divergences from the phase 1b spec above** (found while building):
* Cells with fewer than 3 mined sentences are **not generated** (ADJ106's rule; `synth.py
  --min-bank 1` turns them back on).  The spec only said "reported as thin".  One sentence
  repeated hundreds of times would teach that sentence, not the concept.
* Each bank sentence is used at most 40 times across the tier (`synth.MAX_REUSE`); not in the spec.
* Extra refusal filters, all code: hospital course / outcome words on every sentence; distractors
  must come from the first 8 sentences of a section and name no treatment, result, anatomy or the
  authors; a symptom told as past history ("two years ago", "previous admission") is refused; an
  ECG named next to a non-ECG fact without an ECG label is refused.
* Headings are the 8 mined case-section headings; none is a triage / ED-note heading, so the
  "triage vs physician" contradiction of phase 1 is now "two presentation sections disagree".

**Limits of this tier.**  752 sentences from 308 reports is narrow; a model can memorise
sentences.  Train/dev are split by hash, so a dev record can reuse a train record's sentence:
dev accuracy on templates is not generalisation.  Real-tier documents are excluded from the banks,
so the real dev document's text is not in any template.  Some phrases that also appeared in the
retired Claude templates occur inside mined sentences because they are ordinary clinical English
("history of diabetes mellitus" in 46 records, "family history of CAD" 39, "vital signs within
normal limits" 37); in every case the whole sentence is a mined, attributed bank entry.

**A bug found by reading examples, not by the checks** (phase 1).  The first version numbered
fragments and then shuffled them; every byte range was exact and ~90% of labels named the wrong
predicate.  See `lessons.d/a-byte-range-check-proves-a-label-points-at-its-own-quote.md`; the
phase 1b tests re-derive labels from text for the same reason.

## Paraphrase tier: how it is verified

**Excluded from assembly in phase 1b** (see "What is in it"): the records below were made from
retired Claude-written template text.  The description is kept because the verification method
carries over when the tier is regenerated from mined templates.

Qwen3-8B (Apache-2.0, no thinking) rewrites a fact set and must wrap each fact as
`[[k|words]]`.  Checks, in order, all deterministic except the judge:

1. every fact number appears exactly once; markers well formed (8 dropped: 7 id errors, 1 marker error);
2. strip markers, recompute byte ranges, re-verify bytes;
3. Phi-4-mini (MIT) answers a constrained yes/no for **each** labelled fact against the note
   (23 notes dropped: at least one fact rejected);
4. **negative control:** the same note is asked about one fact with polarity flipped; the judge must
   say "no" (21 notes dropped because it said "yes").  Over the 38 notes that reached this
   control, the judge false-accepted the flipped fact **55% of the time**; Phi-4-mini is a weak
   judge and the control is what makes its "yes" worth anything.  Skipped for contradictory notes;
5. Phi-4-mini free extraction of the note; any mapped fact, negation or pending item found **outside every
   labelled span** (an added fact) drops the note.

Deviation from the brief: it asked for an independent re-extraction check.  I first required the
re-extraction to equal the fact set exactly.  Phi-4-mini's free extraction was too noisy for that
(it repeated one fact up to the token cap, mapped "45-year-old" to `age_over_55`, and so on), and
it yielded 0 of the first 4 notes.  Re-extraction now only detects *added* facts; *lost* and
*altered* facts are caught by the per-fact judge plus the control.  Yield: 17 of 69 (25%).
The first two paraphrase prompts produced list-like copies of the source wording and a pair-of-
facts confusion; the third (gloss + "existing wording" + one worked example) is the one used.
Paraphrases carry unlabelled filler ("presented with chest pain"); a fact the paraphraser added to the
unlabelled filler is only caught if Phi reports it as a mapped/negated/pending fact.

The 7 pilot paraphrases came from the first template file; the template generator was then retuned
(rate balancing) and regenerated, so their `source_template_id` points at an earlier version of that id.
Their `template_source_text_sha256` identifies the exact source text.

## Real tier: how it is verified

Pool: `TRAIN_POOL.json` (543 pre-2026-07 PMC case reports; XML sha256 of all 543 files matched the pool).
No test case was read.  Documents were taken in sha256(PMCID) order and restricted to licences
`cc by` and `cc by-sa` (the pool also holds 183 `cc by-nc*` texts, which I did not label: NC/ND text should
not go into a training set without a decision from the owner).  Sixteen documents were labelled.

* Presentation section: deterministic heuristic (`label_real.py`), logged per document in `meta.section_log`
  (542/543 usable; 450 titled sections, 14 abstract, 5 first paragraphs among the first run's 469 files),
  capped at 1,800 characters at a sentence boundary.  Cap was chosen for CPU time; many presentations are
  cut (4.7k characters in the first one).
* Canonicalizer and remap: labels were first made against an excerpt built by `common.canonicalize`, which keeps
  figure/table captions and joins paragraphs with a blank line, so it is **not** a slice of phase 0's text.
  `remap_real.py` rebuilds phase 0's canonical text with `canon.canonicalize(xml)` (XML sha256 and
  `canonical_text_sha256` both checked against `TRAIN_POOL.json`), re-anchors each quote by exact substring
  (j-th occurrence for repeated quotes), and **rebases the example onto the canonical slice**:
  `text == canonical[excerpt_start : excerpt_start + len(text)]` and `canon_byte_start == excerpt_start + byte_start`.
  The pre-rebase ranges and text hash are kept as `legacy_*`.  **28 of 28 facts re-anchored, 0 dropped, 0 ambiguous**;
  16 documents in, 14 out (the 2 with no agreed fact were already excluded).  Teachers saw the pre-rebase excerpt
  (it contained the extra caption text); every label is nonetheless a verbatim quote of the canonical slice.
  `verify_dataset.py --xml-dir DIR` checks all of this, for any record carrying a pmcid or `canon_*` field regardless
  of its `tier`; without `--xml-dir` such records fail (`--allow-unchecked-real` turns that into a WARN).
* Verifier hardening: ranges are checked by `common.verify_span` (int not bool, `0 <= start < end <= len`,
  non-empty quote, exact bytes) rather than slicing; `test_verifier.py` holds the negative controls.  PMCIDs must match
  `PMC[0-9]{1,10}` before they touch a path; any XML containing `<!ENTITY` is rejected (none of the 543 cached pool
  files contains one; 229 contain a plain DOCTYPE).  GGUF sha256 is verified on load by default; the model directory
  comes from `ADJ105_MODELS` (no default).
* Licence: all 14 real documents are `cc by` (or `cc by-sa`); records carry `pmcid`, `doi`, `licence`,
  and an `attribution` line built from the article's own title/journal/year.  The cached XML has no author
  list, so the line says "Authors: see the DOI".  NC/ND documents are not in the committed data.
* Both teachers extract with constrained JSON.  Every quote is looked up in the canonical bytes;
  quote-verification failure rate: **A 15.9% (33/208), B 37.2% (68/183)** (the model changed a character,
  paraphrased, or truncated).
* Truncation: 12/16 of A's and 13/16 of B's outputs hit the 450-token cap or the repetition guard;
  complete fact objects were salvaged, so late facts in long reports are systematically missed.
* Agreement: same predicate, same polarity, quote spans with intersection-over-union >= 0.5.
  Kept facts: 28 (of 175 verified for A and 115 verified for B); agreement rate (2*matched / total verified) **21.4%**.
  228 disagreement facts logged (`real_disagreements.jsonl`, scratch).
* A deterministic rule then rejected 3 agreed facts: both teachers labelled "46-year-old" as `age_under_40`.
  Agreement is not correctness.  Remaining agreed errors I can see (and did not hand-edit): "shortness of
  breath" as `symptom_quality(pleuritic)`; "acute and severe chest pain" as `pressure_like`;
  "widening QRS" as `ecg(new_q_waves)`.  These are for the audit sample.
* Yield: 14 of 16 documents have >= 1 agreed fact (2 with none are excluded: absence of agreement is not
  evidence of no facts).  Real tier is 28 facts, so about 10x smaller than needed to train on.

## Provenance (rule 4)

Every record has `provenance`.  Synthetic: generator version, seed, vocabulary sha256, the
phrase-bank file hashes, and per unit the bank id (whose row carries PMCID, DOI, licence, canonical
text sha256, byte span and sentence sha256);
paraphrases add paraphraser and checker model sha256, prompt sha256, decoding parameters, and
the judge prompt sha256.  Real: PMCID, DOI/pmid, licence, xml sha256, canonical-text sha256, both teachers'
full provenance blocks (model file sha256, prompt-template sha256, decoding, schema sha256), and
`llama_cpp_system_info`.  Models and licences: `MODELS.md`.

## Audit sample

`audit_sample.jsonl` (100 examples, regenerated, not committed): 14 real, 86 template, with both
teachers' raw outputs where they exist (templates have none: exact by construction).  Claude may be
used **only** to audit it; nothing from it re-enters training.

## Known problems

* The model-built tiers are tiny; the real tier is one 28-fact tier from 14 reports.
* Mined coverage has holes (table above): no `positional`, no negated `tachycardia` /
  `hypotension` / `t_wave_inversion` / radiation / quality cells, one `prior_mi` sentence.  The
  template tier therefore teaches none of those; a model trained on it will not see them.
* Present `unmapped` statements other than age 40-55 and former smoking are never labelled in
  templates (distractor sentences may contain such statements unlabelled), but the real tier's
  teachers did label some; the two tiers disagree on that convention.
* The paraphrase tier is excluded until it is regenerated from mined templates.
* Teacher B (Phi-4-mini 3.8B) is weak: 37% of its quotes are not verbatim, it looped under greedy
  decoding, and as a judge it accepts false statements about half the time.  A stronger second
  family (e.g. an OLMo/Granite 7-8B) would raise agreement but needs ~5 GB of disk and double the CPU time.
* Both teachers share errors, so agreement filters noise, not bias.
* Determinism: temperature 0 and a fixed seed, but CPU float order differs across machines and thread counts;
  verified *labels* are reproducible by `verify_dataset.py`, model *replay* is not byte-exact.
* Run interruptions: a disk-full event (not caused by this work) and a container restart occurred mid-run;
  every JSONL was re-parsed and the real extraction resumed from its own log.

## Committed data and regeneration (rule: nothing non-reproducible lives only in /tmp)

`data/` holds what a model produced and cannot be regenerated byte-exactly:
`para.jsonl` (excluded from assembly), `real.jsonl` (after remap), `real_A.jsonl` / `real_B.jsonl`
(raw teacher outputs), `real_disagreements.jsonl`, `real_audit.jsonl`, `para_log.jsonl`,
`real_remap_log.json`, `real_stats.json`, `measurements.json`, `para_convention_drops.json`.
It also holds the mined phrase banks (`data/phrasebank/`, 0.3 MB gzip) and the template tier
(`data/templates.jsonl.gz`, 1.6 MB) so a reviewer can read them without the XML cache; both
regenerate byte for byte.  Not committed: `train.jsonl`, `dev.jsonl`, `audit_sample.jsonl`.

```
cd code/specs/data/adj105-chest-pain-head-to-head/training
python3 phrasebank/make_exclusions.py                       # -> phrasebank/exclusions.json
python3 phrasebank/mine.py --xml-dir XML_CACHE              # -> data/phrasebank/
python3 synth.py template --n 3000 --seed 105 --out data/templates.jsonl.gz \
    --stats data/templates_stats.json
python3 assemble.py --scratch OUT --templates data/templates.jsonl.gz \
    --para-log data/para_log.jsonl --real-audit data/real_audit.jsonl --extra-manifest data/measurements.json \
    --xml-dir XML_CACHE
python3 verify_dataset.py data/templates.jsonl.gz OUT/train.jsonl OUT/dev.jsonl OUT/audit_sample.jsonl \
    --xml-dir XML_CACHE
```

Verified to reproduce:

| file | sha256 |
|---|---|
| templates.jsonl.gz (3,000) | `b53c0f54436faa645e10da68685d7aec837c5bde6437593364200a26092644d3` |
| templates.jsonl.gz, uncompressed | `bc587730ae99fcacbac6d5d44103ccbad3186505ffcd88ff550517f352c7dde5` |
| train.jsonl (2,866) | `2cae2c91ac2d2f1d004a91e2e54791b667b591ecc021f753e2bb78ccfec4caee` |
| dev.jsonl (148) | `ad852ca15412e26c62cfeb4272670ce20905f394bbb250ddffca3e1c1dec752f` |
| audit_sample.jsonl (100) | `07a6d4bdd98169f30e34e4513d5ddca345e756450fb4853863a34dbf9ebf7121` |

Bank file hashes are in `data/phrasebank/stats.json` (`files_sha256_uncompressed`).
The phase-1 template file (`33471ca1...`) is retired.

(Template bytes depend on CPython's `random` for the seeded sequence; checked on Python 3.13.)
