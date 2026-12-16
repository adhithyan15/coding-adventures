# ADJ106 — pharmacovigilance causality: was drug X the cause of event Y?

Status: **phase 0a (training data + rulebook).** Nothing here has been evaluated against
the benchmark; `benchmark/` is owned by a separate worker and is not read by this
directory's code. The arms below are the design; only the rulebook and the training data
exist so far. Built so far: `rulebook/naranjo.py` (Python, 11 tests), `training/` (PHEE 4,826
records, template 3,000, real 107, phrase bank mined by `training/phrasebank/mine.py`; verifier with negative controls). No extractor has been
trained and no LLM arm has been run.

## 1. The question

Given a case narrative (a published adverse-drug-reaction case report), was drug X the
cause of adverse event Y? The reference answer is the **Naranjo category** the report's
authors assigned (definite >= 9, probable 5-8, possible 1-4, doubtful <= 0). WHO-UMC
categories are a second derived output, scored only where a benchmark item carries a
WHO-UMC label.

## 2. The arms

This follows [ADJ-CPU-FIRST](../../ADJ-CPU-FIRST.md): *nondeterminism at the edges,
recorded; determinism in the core, recomputed.* Extract, do not resolve.

| Arm | What it is | Nondeterministic part |
|---|---|---|
| **A (ours)** | a small provenance-aware CPU extractor (pointer/copy decoder with byte provenance, closed vocabulary, typed abstention, local overrides) -> closed-vocabulary **facts with byte spans** -> deterministic Naranjo/WHO-UMC rulebook -> verifier gate -> category or **abstain** | none at inference; training is the recorded edge |
| **B..** | local open-weights LLMs asked directly for the Naranjo category (and, separately, for the ten item answers) | the model |

The extractor never computes a category. It only emits facts. The rulebook
(`rulebook/naranjo.py`) is the only thing that turns facts into a score, so every
category is recomputable from the cited bytes by anyone, bit-for-bit.

The **verifier gate** (same pattern as ADJ103's pointer extractor + rulebook + verifier):
a fact is admitted to the rulebook only if (1) its span passes the strict byte check
against the case text, (2) its predicate and value are in the closed vocabulary, (3) it
does not contradict another admitted fact (same predicate, different value). A failed
span is dropped (the item becomes `not_reported`, never guessed). A contradiction makes
the whole case `abstain`.

## 3. Metrics

Per benchmark item and arm, the answer is one of **right / wrong / abstain** on the
Naranjo category (exact category match against the author-reported category).

* **Right / wrong / abstain counts** and the derived selective accuracy.
* **Risk-coverage:** coverage = fraction answered; risk = error rate on answered items;
  reported as a curve for arms that expose a confidence, otherwise as a single point.
* **Per-item agreement:** for each of the ten Naranjo items, agreement of the arm's item
  answer with the author's (needs the benchmark's per-item gold; reported only where it
  exists).
* **Score error:** |predicted - author| on the integer Naranjo total, secondary to the
  category.
* **Citation validity:** fraction of emitted facts whose byte span re-verifies against the
  case text under the strict check (section 5); LLM arms are scored on spans they are
  asked to cite.
* **CPU time, peak RAM, parameter count** per item, measured not estimated.
* **Bit-exact replay:** re-running the pipeline from the recorded facts reproduces the
  identical output bytes (sha256 equality). For arm A the recorded edge is the extractor
  output; for LLM arms it is the raw completion.

## 4. Fact vocabulary (closed)

A **fact** is `{id, predicate, polarity, value, quote, byte_start, byte_end[, attrs][, args]}`.
`attrs` is a closed dict on two predicates (`subject_disorder.role` in `subject|indication`,
`dose.aspect` in `amount|frequency`); `args` exists only on `drug_ae_link`
(`{"drugs": [fact ids], "events": [fact ids]}`, which must point at `drug_mention` /
`ae_mention` facts).

* `byte_start`/`byte_end` are half-open **UTF-8 byte** offsets into the example `text`;
  `quote` is the exact bytes. `polarity` is `present` (the span asserts it), `negated`
  (the span denies it) or `not_reported` (nothing in the text; **no span**, the state of
  every item the extractor finds no evidence for. It is never stored in training
  data, it is the absence of a fact, and the rulebook materialises it).
* Item predicates carry the Naranjo answer in `value` and have `polarity = present`
  (the span asserts that answer). `negated` is used by the mention-type predicates.

| Predicate | Values | Naranjo item |
|---|---|---|
| `drug_mention` | `suspect` \| `concomitant` \| `therapeutic` (PHEE: drug in a potential-therapeutic event, not a suspected cause) | |
| `ae_mention` | | |
| `drug_ae_link` | (`args`: drug fact ids, event fact ids; span = the connective, e.g. "induced"); polarity `negated` for "not related to" | |
| `temporal_sequence` | `compatible` (event after drug) \| `incompatible` (event before / without exposure) | Q2 |
| `time_to_onset` | free-form quote (e.g. "after 3 days") | supports Q2 |
| `dechallenge` | `positive` \| `negative` \| `not_done` | Q3 |
| `rechallenge` | `positive` \| `negative` \| `not_done` | Q4 |
| `alternative_causes` | `present` \| `absent` | Q5 |
| `placebo_given` | `reaction_recurred` \| `no_reaction` | Q6 |
| `drug_level_toxic` | `toxic` \| `not_toxic` | Q7 |
| `dose_response` | `yes` \| `no` | Q8 |
| `previous_similar_reaction` | `yes` \| `no` | Q9 |
| `objective_evidence` | `yes` \| `no` | Q10 |
| `prior_literature_reports` | `yes` \| `no` | Q1 |
| `subject_age`, `subject_sex`, `subject_disorder` | (`subject_disorder` has `role` `subject` or `indication`) | |
| `dose` | `aspect` `amount` \| `frequency` | |
| `route`, `duration` | | |

PHEE has some roles outside this vocabulary (race, population, the structural
`Treatment`/`Subject` wrappers, therapeutic effects); they are **logged, not mapped**
(section 7).

## 5. Strict span check

`verify_span(raw_bytes, start, end, quote)` is true iff `start` and `end` are `int` and not
`bool`, `0 <= start < end <= len(raw_bytes)`, `quote` is a non-empty `str`, and
`raw_bytes[start:end] == quote.encode()`. Plain Python slicing would accept negative,
reversed, clamped or boolean ranges. (Same function as ADJ105's `common.verify_span`.)

## 6. Rulebook design (`rulebook/`)

### 6.1 Naranjo (Naranjo CA et al., Clin Pharmacol Ther 1981;30:239-45)

| # | Question | Yes | No | Don't know |
|---|---|---|---|---|
| 1 | Previous conclusive reports on this reaction? | +1 | 0 | 0 |
| 2 | Did the event appear after the suspected drug was given? | +2 | -1 | 0 |
| 3 | Did it improve when the drug was stopped or a specific antagonist given? | +1 | 0 | 0 |
| 4 | Did it reappear when the drug was re-administered? | +2 | -1 | 0 |
| 5 | Are there alternative causes that could on their own have caused it? | -1 | +2 | 0 |
| 6 | Did it reappear when a placebo was given? | -1 | +1 | 0 |
| 7 | Drug detected in blood/fluids in toxic concentrations? | +1 | 0 | 0 |
| 8 | More severe when dose increased / less severe when decreased? | +1 | 0 | 0 |
| 9 | Similar reaction to same or similar drugs in any previous exposure? | +1 | 0 | 0 |
| 10 | Confirmed by objective evidence? | +1 | 0 | 0 |

Total -4..+13. Categories: **definite** >= 9, **probable** 5-8, **possible** 1-4,
**doubtful** <= 0.

Fact -> answer map: `prior_literature_reports yes/no`; `temporal_sequence compatible`=yes,
`incompatible`=no; `dechallenge positive`=yes, `negative`=no, `not_done`=dk;
`rechallenge` likewise; `alternative_causes present`=yes (-1), `absent`=no (+2);
`placebo_given reaction_recurred`=yes (-1), `no_reaction`=no (+1); `drug_level_toxic
toxic`=yes, `not_toxic`=no; `dose_response`, `previous_similar_reaction`,
`objective_evidence` yes/no. An item with no fact is `not_reported` = don't know = 0, the
convention case-report authors use when the text is silent.

### 6.2 Abstention ("unassessable")

The score is always computable. The *category answer* abstains when
1. there is no admitted `drug_mention`, `ae_mention` or non-negated `drug_ae_link`
   (nothing to assess);
2. **key facts** are not reported: `temporal_sequence` (Q2, range -1..+2) or
   `alternative_causes` (Q5, range -1..+2). These are the two items that no author omits
   and whose absence moves the score most, so a category built without them is a guess;
3. two admitted facts give different values for one item (contradiction; never resolved).

The result also carries the sound **interval** [lo, hi] over every unreported item taking
each allowed value, as evidence for risk-coverage analysis (not used to answer).

### 6.3 WHO-UMC (derived output)

WHO-UMC is a verbal scale, not an algorithm; this is *our* operationalisation from the
same facts, applied in order (first match wins):

1. contradiction, or `temporal_sequence` not reported -> **unassessable**
2. `temporal_sequence = incompatible` -> **unlikely**
3. `alternative_causes` not reported -> **conditional** (more data needed)
4. `rechallenge = negative` -> **unlikely**
5. `dechallenge = negative` and `alternative_causes = present` -> **unlikely**
6. `alternative_causes = absent`, `dechallenge = positive`, `objective_evidence = yes`
   (rechallenge positive or not done) -> **certain**
7. `alternative_causes = absent`, `dechallenge = positive` -> **probable**
8. otherwise -> **possible**

### 6.4 ADJ vs a Python evaluator

**Choice: a deterministic Python reference evaluator** (`rulebook/naranjo.py`), not an
`.adj` rulebook. ADJ48 evaluates `contributes <logit> from <predicate> to <hypothesis>`
as additive log-odds and reports a ranked posterior. `let total = sum(slot)` exists, and
`contributes ... from total >= 9 to definite` could in principle band an integer, but:
(a) the engine answers with posteriors and a leader/kickback decision, not an integer
score and a category; (b) the yes/no/don't-know -> {+2,-1,0} mapping needs a per-item
table that ADJ would encode as 2-3 clauses per item with the logit scale standing in for
integer points, so "score = 3" would be read back out of a posterior; (c) `adj-lang-cli`
exists (`code/packages/rust/adj-lang-cli`) but was not built or run in this phase (disk and CPU budget). We did not
verify that ADJ can do this and do not claim it cannot; the gap is "integer additive
scoring with banded categories is not a native ADJ output", recorded for the ADJ language
owners. The Python evaluator is ~150 lines, has exact boundary tests, and is the
reference an ADJ port must reproduce.

## 7. Training data (`training/`)

Three tiers, all in one record shape `{id, tier, split, text, text_sha256, facts[],
meta, provenance}`, all re-verifiable by `training/verify_dataset.py` with no model and
no network.

| Tier | Source | Labels | Item (Naranjo) facts? |
|---|---|---|---|
| `phee` | PHEE, human-annotated PubMed case-report sentences | humans | **no**: PHEE has no dechallenge/rechallenge/etc. labels |
| `template` | fact-first generator over a **phrase bank mined from licensed real text** (`training/phrasebank/`) | the label the miner derived for each real sentence (two classifiers / authors' table) | yes, only for values with >= 3 mined sentences |
| `real_naranjo` | Europe PMC open-access case reports (pre-2026-07-01) that print an item-by-item Naranjo table or explicit per-item answers | deterministic regex/table extraction of *explicit* statements | yes, real but few |

PHEE licences: Hugging Face mirror `mneb/phee` declares MIT; upstream repository
`ZhaoyueSun/PHEE` carries `LICENSE` = MIT, "Copyright (c) 2025 Sun Zhaoyue" (fetched from
the `master` branch; there is no `main`). Both recorded with sha256 in
`training/DATASET.md`. Caveat: the sentences are PubMed abstracts whose own copyright
belongs to publishers; the MIT grant covers the annotations and release, not an
independent grant from the abstracts' rightsholders.

Splits: PHEE's own train/validation/test are kept. Template and real records are assigned
by a hash of their id.

The full counts, the unmapped-role log, cue frequencies and the real-data yield are in
`training/DATASET.md` (numbers generated from `training/data/manifest.json`). Headline,
honestly: PHEE has **no** Naranjo-item labels (dechallenge words appear in ~4% of its
sentences, rechallenge in <1%); the template tier is built only from mined real sentences
(owner's rule, 2026-12-16: no Claude-written training prose), so rare item values are missing; the real tier yields 107 documents of 602 downloaded (613 candidates) and is
skewed to favourable values.

## 8. Layout

```
README.md                  this spec
rulebook/naranjo.py        Naranjo + WHO-UMC evaluator, abstention, interval
rulebook/test_naranjo.py   boundary and abstention tests
training/                  data, generators, verifier, DATASET.md
benchmark/                 owned by another worker; not read here
```
