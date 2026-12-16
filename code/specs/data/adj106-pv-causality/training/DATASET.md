# ADJ106 phase 0a -- training set card

Status: **phase 0a.** Three tiers. Only one of them (`phee`) is human-annotated, and it has
**no Naranjo-item labels**. The Naranjo-item labels come from (a) synthetic fact-first
templates, whose labels are exact by construction but whose text is a few dozen phrasings,
and (b) a small set of real open-access case reports that print an item-by-item Naranjo
table. Read "Limits" before using any number below. All counts in this file are generated
by `make_manifest.py` + `make_card.py` from the committed files (`data/manifest.json`).

Record shape: `{id, tier, split, text, text_sha256, facts[], meta, provenance}`; a fact is
`{id, predicate, polarity, value, quote, byte_start, byte_end[, attrs][, args]}` with UTF-8
**byte** offsets, half-open, into `text`. Vocabulary: README section 4 (also `common.py`).
`python3 verify_dataset.py data/*.jsonl.gz --xml-dir raw/epmc` re-checks everything with no
model and no network; `test_verifier.py` holds the negative controls (each corrupts one
thing in a good record and asserts the verifier objects).

## Tiers

| Tier | Source | Labels from | Naranjo-item facts | Model involved |
|---|---|---|---|---|
| `phee` | PHEE v1 (mneb/phee mirror), human-annotated PubMed case-report sentences | human annotators; roles mapped by `ingest_phee.py` | **none** | none |
| `template` | `synth.py`, seed 106 | the sampled fact set (fact-first) | yes, synthetic | none |
| `real_naranjo` | Europe PMC open-access case reports, first published before 2026-07-01 | deterministic table parsing of explicit rows, total-verified | yes, real but few and mostly the "easy" items | none |

Splits: PHEE keeps its own train/validation/test. Template: sha256 of `adj106-split:<seed>:<i>`
mod 100 (5% test, 5% validation, 90% train). Real: sha256 of `adj106-split:<PMCID>` mod 100 (15% / 15% / 70%).

## Licences

* **PHEE**: the Hugging Face mirror `mneb/phee` declares `license: mit`. The upstream
  repository `ZhaoyueSun/PHEE` carries a `LICENSE` file (branch `master`; no `main` branch)
  that reads "MIT License / Copyright (c) 2025 Sun Zhaoyue". Copies of both are in `licenses/`; hashes below. **Caveat:** the
  sentences are PubMed abstracts; the MIT grant covers the annotations and the release, it is
  not a grant from the abstracts' publishers. Redistribution of PHEE text should be reviewed
  by whoever owns that decision.
* **template**: generated here, no third-party text.
* **real_naranjo**: only articles whose own `<license>` element is CC BY or CC BY-SA
  (`extract_real.licence_ok`; NonCommercial and NoDerivatives wording rejects). This run: 107 CC BY,
  0 CC BY-SA. Each record keeps its `licence_text`, DOI, title, journal and `firstPublicationDate`;
  the canonical text of the article is committed inside the record because the licence allows
  redistribution with attribution (**attribution = the `provenance` block; the article text in
  `text` is a derivative**: table rows and body text, NFC-normalised and whitespace-collapsed).
  The source XML is *not* committed (`raw/` is git-ignored); `provenance.xml_sha256` plus the
  PMCID let anyone re-fetch it, and `verify_dataset.py --xml-dir` recomputes the facts from it.

## What the real tier is, and is not

`fetch_real.py` ran three Europe PMC searches (all restricted to open access, CC BY / CC BY-SA,
`FIRST_PDATE` up to 2026-06-30; the 2026-07-01 boundary is enforced both in the query and per
article, and nothing dated later was fetched or read). One query (`"suspected drug was administered"`) failed with HTTP 503 in the run that produced the
candidate list and contributed nothing. 613 candidates (by PMCID) were found, 602 downloaded (11
fetch failures: HTTP 503/timeouts), at under 2 requests/second, response size capped at 8 MB.
`extract_real.py` then admits a document only if all of: licence ok; date before cutoff; the
article is a case report (Europe PMC `pubType` says so, or the title says case/patient);
exactly one table with >= 6 recognised Naranjo question rows; at least one row whose answer is
stated; **the authors' printed total equals the total recomputed from the extracted answers
by `rulebook/naranjo.py`**; no duplicate item rows. Rejection counts are in the table below.

* An answer is read three ways, in this order: `word` (an explicit Yes/No/Do not know cell or
  "0 (do not know)"), `mark` (the only non-empty cell under a Yes/No/Don't-know header),
  `score` (the awarded score equals exactly one of the row's printed point values). When
  "no" and "do not know" both print 0 and nothing else disambiguates (`ambiguous_zero`,
  289 item-rows), **no fact is emitted** for the item and `meta.item_answers` records why.
  This is why `prior_literature_reports=no`, `objective_evidence=no`, `drug_level_toxic=*` are rare.
* Requiring the printed total to match is deliberate: it catches mis-aligned columns and
  authors who answered "Alternative causes ruled out? Yes". It costs 33 documents that print
  no total and 22 whose total disagrees with their own rows (author arithmetic or my
  misreading; both dropped, neither repaired).
* Prose-only reports ("Naranjo score = 4: previous reports (1 point), ...") are **not**
  extracted: the phrasing is too varied for a deterministic regex whose output I could verify
  against a total. 225 documents had no item table (most mention Naranjo only in prose).
* Every real example's `text` is the *whole* article including its Naranjo table, and the
  item facts cite the table row. A model trained on this tier learns to read an explicit
  scoring table; it does not learn to infer dechallenge from narrative. The narrative-only
  case (what the benchmark asks) is covered, with exact labels, only by the template tier.
* `meta.stated_total` is the authors' own score; the benchmark worker may want it.

## Synthetic tier: how labels stay exact

`synth.py` samples a case (demographics, drug, concomitant drug, event, onset, and for each of
the ten items either "not reported" or a value, with 85/20% favourable values for
"likely"/"unlikely" cases), picks one template per fact, renders sentences and removes the
`[[role|text]]` markers while recording where each span lands. 6% of cases get a deliberate
contradiction (two conflicting values for one item; the rulebook must abstain), 15% are
"sparse", 0-2 *trap* sentences per case mention discontinuation / placebo / dose / restarting
without stating an outcome and carry **no** label, and some cases carry a negated drug->event
link for a concomitant drug. Item sentences say "the drug"/"the reaction" and never name them,
so every drug or event name in a text is labelled. Gold (`meta.gold`) is computed by the
rulebook from the facts: Naranjo score/category/abstention, and WHO-UMC.

Independent checks (`test_synth.py`): (1) every labelled quote matches a template registered for
exactly its (predicate, value); (2) a hand-written keyword classifier that reads only the
quote agrees on every item fact (writing it found classifier gaps, not label errors; each was
inspected); (3) the score recomputed from the facts equals arithmetic on the sampled answers
written independently of the rulebook; (4) every record verifies; (5) traps carry no label;
(6) links point to a same-sentence drug and event; (7) determinism.

Template gold distribution (3000 records): Naranjo definite 61, probable 845, possible 549, doubtful 456,
abstain 1089 (908 key fact not reported, 181 contradiction). WHO-UMC: unlikely 961, unassessable 652, possible 557,
certain 288, conditional 276, probable 266.

## PHEE tier

`ingest_phee.py` converts character offsets to byte offsets in one pass and re-checks every
span with the strict check; a record with any failing span would be dropped and counted (none
were; one record has no mappable fact and is dropped). Role mapping is in the script header.
PHEE's inputs are all ASCII, so character and byte offsets coincide in this data; the
conversion is nonetheless exercised on non-ASCII text in `test_phee.py` and `test_verifier.py`.
PHEE annotates only asserted content: there is no negation, no `not_reported`, and no
Naranjo item. "Subject" and "Treatment" wrapper spans, race and population are logged, not
mapped (table below). Potential-therapeutic events keep their drug (as
`drug_mention=therapeutic`) but their effect and trigger are logged as unmapped, so a
therapeutic effect is never labelled an adverse event.

### How often do Naranjo-item cues even appear in PHEE?

Keyword counts over the *text* (crude regexes in `ingest_phee.CUES`; a hit means the sentence
talks about the item, not that it answers it). Even the most frequent family, dechallenge
words, occurs in about 4% of PHEE sentences; rechallenge words in under 1%; placebo,
dose-response, drug-level and previous-reaction cues in well under 1%. PHEE is single sentences or short
abstract excerpts, so a PHEE-trained extractor can learn drug / event / link / demographics /
dose / route / duration / onset, and nothing about the Naranjo items.

## Limits (read these)

* The `real_naranjo` tier has 107 documents (72 train / 17 validation / 18 test) and they are
  dominated by `temporal_sequence=compatible` (106), `dechallenge=positive` (95),
  `prior_literature_reports=yes` (79), `objective_evidence=yes` (75),
  `rechallenge=not_done` (77). Negative or rare values (`temporal_sequence=incompatible`: 0,
  `dechallenge=negative`: 1, `rechallenge=negative`: 4) are almost absent: case reports that
  publish a Naranjo table are, by selection, reports of probable ADRs.
* The three Europe PMC queries are a *sample* of Naranjo-bearing case reports, not an
  exhaustive census (one query failed; the searches need "Naranjo" and a phrase typical of the table).
* The template tier has 70 item phrasings in fixed sentence layouts; a model can learn the
  generator. It is a prior for item semantics, negation, contradiction and span copying.
  Validation/test splits of the template tier are in-distribution for the generator.
* WHO-UMC here is **our operationalisation** of a verbal scale (README 6.3), not the official procedure.
* ADJ105's `canon.py` is copied byte-for-byte (sha256 below) but is not used for the real tier:
  `canon_tables.py` replaces it, keeping table rows and `<floats-group>` tables (see
  `lessons.d/jats-tables-live-in-floats-group-outside-body-so-a-canonicalizer-that.md`).

## Numbers (generated)

### Canonicalizer v2: e-mail redaction (hardening commit)

`canon_tables.canonicalize` now replaces every author e-mail address (correspondence lines)
with the fixed string `[email redacted]` (bounded-quantifier regex `canon_tables.EMAIL_RE`).
It is deterministic, so `verify_dataset.py --xml-dir` still recomputes the stored text from
the XML bytes. **35 addresses were redacted** across the 107 admitted articles; no `@`
remains in `real_naranjo.jsonl.gz`. Real-tier counts did not change (107 documents, 618 facts).
Changed hashes: `real_naranjo.jsonl.gz` `c50b77af623aa824bdb9e715fa04e9b74b312ea9fb7ad3e38c06bb51a85b38c9` -> `f115b160b0e86254c6d5c5f83f64b0f3033af835f1efe468de03a484882bcb51`;
`canon_tables.py` `71a2b9abca03387223eb96add989c6a851db58686182fd7337d21dc7cef96f4b` -> `d3474dec50c33e1b545d1ae116a816195ec58c8e08974fe86fc1059311829c7f`. Per-article canonical-text hashes: `data/real_naranjo_stats.json`.


### Records and facts per tier and split

| tier | train | validation | test | records | facts |
|---|---|---|---|---|---|
| phee | 2897 | 961 | 968 | 4826 | 21397 |
| real_naranjo | 72 | 17 | 18 | 107 | 618 |
| template | 2705 | 138 | 157 | 3000 | 42564 |

### Facts per predicate: `phee`

| predicate=value | facts |
|---|---|
| ae_mention | 4733 |
| dose | 582 |
| drug_ae_link | 4436 |
| drug_mention=concomitant | 1202 |
| drug_mention=suspect | 5310 |
| drug_mention=therapeutic | 719 |
| duration | 154 |
| route | 631 |
| subject_age | 691 |
| subject_disorder | 2065 |
| subject_sex | 562 |
| time_to_onset | 312 |

### Facts per predicate: `real_naranjo`

| predicate=value | facts |
|---|---|
| alternative_causes=absent | 79 |
| alternative_causes=present | 16 |
| dechallenge=negative | 1 |
| dechallenge=not_done | 1 |
| dechallenge=positive | 95 |
| dose_response=yes | 18 |
| drug_level_toxic=not_toxic | 5 |
| drug_level_toxic=toxic | 2 |
| objective_evidence=no | 3 |
| objective_evidence=yes | 75 |
| placebo_given=no_reaction | 7 |
| previous_similar_reaction=no | 14 |
| previous_similar_reaction=yes | 6 |
| prior_literature_reports=no | 8 |
| prior_literature_reports=yes | 79 |
| rechallenge=negative | 4 |
| rechallenge=not_done | 77 |
| rechallenge=positive | 22 |
| temporal_sequence=compatible | 106 |

### Facts per predicate: `template`

| predicate=value | facts |
|---|---|
| ae_mention | 3495 |
| alternative_causes=absent | 1453 |
| alternative_causes=present | 897 |
| dechallenge=negative | 371 |
| dechallenge=not_done | 434 |
| dechallenge=positive | 1286 |
| dose | 3000 |
| dose_response=no | 150 |
| dose_response=yes | 262 |
| drug_ae_link | 3495 |
| drug_level_toxic=not_toxic | 118 |
| drug_level_toxic=toxic | 205 |
| drug_mention=concomitant | 2021 |
| drug_mention=suspect | 5409 |
| duration | 1216 |
| objective_evidence=no | 571 |
| objective_evidence=yes | 977 |
| placebo_given=no_reaction | 75 |
| placebo_given=reaction_recurred | 48 |
| previous_similar_reaction=no | 208 |
| previous_similar_reaction=yes | 304 |
| prior_literature_reports=no | 298 |
| prior_literature_reports=yes | 498 |
| rechallenge=negative | 183 |
| rechallenge=not_done | 168 |
| rechallenge=positive | 599 |
| route | 1818 |
| subject_age | 3000 |
| subject_disorder | 2096 |
| subject_sex | 3000 |
| temporal_sequence=compatible | 1586 |
| temporal_sequence=incompatible | 960 |
| time_to_onset | 2363 |

### PHEE input files (sha256 of the downloaded bytes)

| file | sha256 |
|---|---|
| LICENSE.upstream | 0496a9a5addf622bb0b909f116a5279554f4982c4ff2f3c04cc2dfb5b7e28302 |
| test.jsonl | bb0c62089affb9c454cb314c3eae90f0c4f9d62707c37eace7d5e9666a58e90c |
| train.jsonl | 10966bc3204b160904742d0d5cfece1f47ecb8aa5424a1b6cd34e9ad4619203d |
| validation.jsonl | 8412639db107123fca8e93be97aad9509c2d748473388a872e26cbba33cc8751 |

### PHEE roles not mapped (counts of annotated spans)

| role | spans | why |
|---|---|---|
| Subject | 2502 | structural wrapper around finer Subject.* roles |
| Subject.Population | 458 | no population-count predicate |
| Subject.Race | 65 | no race predicate in the closed vocabulary |
| Treatment | 5328 | structural wrapper around finer Treatment.* roles |
| potential therapeutic event/Effect | 126 | a therapeutic effect is not an adverse event |
| potential therapeutic event/trigger | 534 | a therapeutic-event trigger is not a drug->harm link |

### PHEE keyword cues (records containing at least one match)

| cue family | train | validation | test |
|---|---|---|---|
| alternative_cause | 12 (0.4%) | 5 (0.5%) | 4 (0.4%) |
| causality_scale | 23 (0.8%) | 5 (0.5%) | 11 (1.1%) |
| dechallenge | 118 (4.1%) | 32 (3.3%) | 34 (3.5%) |
| dechallenge_outcome | 87 (3.0%) | 31 (3.2%) | 20 (2.1%) |
| dose_response | 7 (0.2%) | 3 (0.3%) | 5 (0.5%) |
| drug_level | 15 (0.5%) | 4 (0.4%) | 9 (0.9%) |
| placebo | 4 (0.1%) | 2 (0.2%) | 7 (0.7%) |
| previous_reaction | 2 (0.1%) | 0 (0.0%) | 1 (0.1%) |
| rechallenge | 24 (0.8%) | 6 (0.6%) | 8 (0.8%) |
| recurrence | 55 (1.9%) | 9 (0.9%) | 15 (1.5%) |

### Real Naranjo-item extraction (Europe PMC)

```json
{
 "admitted": 107,
 "candidates_in_index": 613,
 "docs_seen": 602,
 "facts": 618,
 "failed_queries": {
  "\"suspected drug was administered\"": "HTTPError: HTTP Error 503: Service Temporarily Unavailable"
 },
 "index_rejected": {
  "fetch": 11
 },
 "methods": {
  "ambiguous_zero": 289,
  "mark": 44,
  "score": 533,
  "word": 201
 },
 "n_items_hist": {
  "10": 104,
  "9": 3
 },
 "per_predicate": {
  "alternative_causes/absent": 79,
  "alternative_causes/present": 16,
  "dechallenge/negative": 1,
  "dechallenge/not_done": 1,
  "dechallenge/positive": 95,
  "dose_response/yes": 18,
  "drug_level_toxic/not_toxic": 5,
  "drug_level_toxic/toxic": 2,
  "objective_evidence/no": 3,
  "objective_evidence/yes": 75,
  "placebo_given/no_reaction": 7,
  "previous_similar_reaction/no": 14,
  "previous_similar_reaction/yes": 6,
  "prior_literature_reports/no": 8,
  "prior_literature_reports/yes": 79,
  "rechallenge/negative": 4,
  "rechallenge/not_done": 77,
  "rechallenge/positive": 22,
  "temporal_sequence/compatible": 106
 },
 "per_split": {
  "test": 18,
  "train": 72,
  "validation": 17
 },
 "queries": [
  "\"Naranjo\" AND \"suspected drug\"",
  "\"suspected drug was administered\"",
  "\"Naranjo\" AND \"case report\" AND \"rechallenge\""
 ],
 "rejections": {
  "duplicate_item_rows": 5,
  "licence_rejected": 9,
  "multiple_item_tables": 5,
  "no_item_table": 225,
  "no_total_to_verify": 33,
  "not_typed_case_report": 155,
  "table_states_no_answers": 41,
  "total_mismatch": 22
 },
 "total_checked": 107
}
```

`canon.py` sha256 (identical to ADJ105's copy at `origin/claude/adj-105-chest-pain-benchmark`):
`2388adca8fca60e7d13116984c55532ecff277e21ddf7835b1952edb1fc3055f`.

Reproduce: `reproduce.sh`. Re-verify: `python3 verify_dataset.py data/*.jsonl.gz --xml-dir raw/epmc && python3 -m pytest -q`.
