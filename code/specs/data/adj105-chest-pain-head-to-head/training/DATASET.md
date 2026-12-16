# ADJ105 phase 1 -- training set card

Status: **phase 1, small.**  The template tier meets its target; the model-built tiers
(paraphrase, real) are small because of CPU time, not by design.  Numbers below are
exact for the files whose hashes are in `dataset_manifest.json`.

## What is in it

| Tier | Examples | Facts | Labels come from | Model involved |
|---|---|---|---|---|
| `template` | 3,000 (2,853 train / 147 dev) | 27,708 | the fact set itself; bytes recovered from `[[...]]` markers | none |
| `paraphrase` | 15 (train) of 69 attempted (2 more dropped by the palpation change below) | 77 | the same fact set, re-expressed by Qwen3-8B, span-marked, verified | Qwen3-8B (Apache-2.0) writes; Phi-4-mini (MIT) checks |
| `real` | 14 (13 train / 1 dev) of 16 labelled | 28 | two-teacher agreement on verified quotes | Qwen3-8B and Phi-4-mini |

Targets were 2,000-5,000 template examples (met) and "as many paraphrases as CPU time
allows" (17).  The real tier is 16 documents out of a 543-document pool.
At about 3.5 min (A) + 2 min (B) per document on a shared 2-thread CPU, labelling the
whole pool would take roughly 50 hours.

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
  REVIEW:** if the owner prefers `unmapped`, change `templates.py` back and regenerate.
  Consequences: the 2 paraphrases that carried a v1 `unmapped` palpation fact were dropped
  (`data/para_convention_drops.json`); the real tier is unaffected (teachers were not
  told either way, and no agreed real fact is a palpation statement).
* **Ages 40-55 are `unmapped`** (the rulebook has no predicate there).
* **`pending` items are `unmapped`**, so they contribute nothing to the rulebook (abstention).

## Synthetic tier: how labels stay exact

`synth.py` samples a fact set from 11 archetypes (STEMI, NSTEMI, stable angina,
low-risk undifferentiated, pleuritic MSK, chest-wall MSK, GERD, PE mimic, anxiety,
sparse/pending, shock, high-risk with negative work-up), resolves exclusive groups
(one precipitator, one vitals state, one troponin pattern), then adds negations,
unmapped statements, pending items, and (14%) triage-vs-physician contradictions in
which both claims are labelled and neither is resolved.  Prose is built from
hand-written fragments (`templates.py`: 158 affirmative, 73 negated phrasings, plus
unmapped, pending and filler) in four layouts and a contradiction layout.  The marked
span is stripped and its byte range recomputed.

Coverage (rulebook-naive posterior stratum, an approximation, not the engine's answer):
`<0.05`: 1,244; `0.05-0.15`: 556; `0.15-0.40`: 332; `0.40-0.80`: 256; `>=0.80`: 627 examples (all synthetic tiers).
Label distribution per predicate and polarity: `dataset_manifest.json`.  The thinnest
cells are `ecg(new_q_waves)|present` and `symptom_quality(radiates_both_arms)|present`
(about 120-130 each); several negated cells are common because explicit denial is the
main thing being taught.

**A bug found by reading examples, not by the checks.**  The first version numbered
fragments and then shuffled them; every byte range was exact and ~90% of labels named
the wrong predicate.  Fix and independent test (`test_synth.py`) are in
`lessons.d/a-byte-range-check-proves-a-label-points-at-its-own-quote.md`.

Limits of this tier: ~230 phrasings and fixed layouts mean a model can learn the
generator.  It is a prior for negation, contradiction and span-copying, not a
substitute for real text.  Train/dev are split by a hash, so dev is *in-distribution
for the generator*; do not read dev accuracy on templates as generalisation.

## Paraphrase tier: how it is verified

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
  of its `tier`; without `--xml-dir` it prints a WARN that real records were not canonically checked.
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

Every record has `provenance`.  Synthetic: generator version, seed, vocabulary sha256;
paraphrases add paraphraser and checker model sha256, prompt sha256, decoding parameters, and
the judge prompt sha256.  Real: PMCID, DOI/pmid, licence, xml sha256, canonical-text sha256, both teachers'
full provenance blocks (model file sha256, prompt-template sha256, decoding, schema sha256), and
`llama_cpp_system_info`.  Models and licences: `MODELS.md`.

## Audit sample

`audit_sample.jsonl` (100 examples, regenerated, not committed): 14 real, 15 paraphrase, 71 template, with both
teachers' raw outputs where they exist (templates have none: exact by construction).  Claude may be
used **only** to audit it; nothing from it re-enters training.

## Known problems

* The model-built tiers are tiny; the real tier is one 28-fact tier from 14 reports.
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
`para.jsonl`, `real.jsonl` (after remap), `real_A.jsonl` / `real_B.jsonl` (raw teacher outputs),
`real_disagreements.jsonl`, `real_audit.jsonl`, `para_log.jsonl` (raw paraphrase, judge and control outputs),
`real_remap_log.json`, `real_stats.json`, `measurements.json`, `para_convention_drops.json`.
Not committed (both regenerate exactly): `templates.jsonl`, `train.jsonl`, `dev.jsonl`, `audit_sample.jsonl`.

```
cd code/specs/data/adj105-chest-pain-head-to-head/training
python3 synth.py template --n 3000 --seed 105 --out OUT/templates.jsonl
python3 assemble.py --scratch OUT --templates OUT/templates.jsonl \
    --para-log data/para_log.jsonl --real-audit data/real_audit.jsonl --extra-manifest data/measurements.json
python3 verify_dataset.py OUT/train.jsonl OUT/dev.jsonl --xml-dir XML_CACHE
```

Verified to reproduce (the template hash is unchanged by the verifier work; train/dev/audit changed once because real examples were rebased onto phase 0's canonical slice):

| file | sha256 |
|---|---|
| templates.jsonl | `33471ca18d81d1aec0bea77c2ed20ad2c430908e958bf29838824dcf9b767d49` |
| train.jsonl (2,881) | `31368727a8fb1b21e3c4ae459bcf69ed7d592d99d900a908197513969413641a` |
| dev.jsonl (148) | `d85a09f645a7b3dd2c665006db8a0aab1ec4500fd2d9a723c135e00c5f67824c` |
| audit_sample.jsonl (100) | `6cf1e6f0d7183fcc8580a11e2df795dd945f5234a65a5e3c8cba3ad510a78f4b` |

(Template bytes depend on CPython's `random` for the seeded sequence; checked on Python 3.13.)
