# ADJ106 — pharmacovigilance causality: was drug X the cause of event Y?

Status: **phase 2d (warm-start / low-weight silver fine-tune; negative, v2 stays the extractor of record) in section 13;
phase 2c (real-narrative silver labels; negative result) in section 12;
phase 3 (local open-weights LLM arms vs extractor v2, benchmark DEV split only) in section 11; phase 2 (extractor)
in section 9, extractor v2 (two label layers) in section 10; phases 0a-1 below are unchanged.** `arms/` is the only
code here that reads `benchmark/`, and only through a loader that drops test cases before opening any file
(section 12's dev diagnostic also goes through it). The paragraph below is the phase-0a status, kept as written.
Phase 0a was: **training data + rulebook.** Nothing here has been evaluated against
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
training/silver/           phase 2c: real-narrative silver labels (section 12): fetch, benchmark wall,
                           local-model pointer runner, deterministic acceptance, precision check
extractor/                 phase 2: pointer extractor (v2, two label layers: section 10; v1: section 9),
                           pipeline, verifier, evaluation; FINDINGS.md; results/v1/ holds v1's results;
                           train_silver.py / evaluate_silver.py / dev_diagnostic.py and results/silver/ (section 12)
                           train_silver2.py / select_2d.py and results/silver2/ (section 13)
arms/                      phase 3: local-LLM arms + extractor v2 (v1 reference) on the benchmark dev split (section 11)
benchmark/                 owned by another worker; read only by arms/devset.py (dev split only)
```

## 9. Phase 2: extractor (`extractor/`)

Written before the code (CLAUDE.md "specs first"); the numbers it produced are in
`extractor/results/v1/FINDINGS_v1.md` (archived when v2, section 10, replaced it), and any
divergence is listed in section 9.9.

### 9.1 What it is

A small pointer-only tagger trained from scratch on CPU. **Input:** the UTF-8 bytes of a
narrative. **Output:** closed-vocabulary facts (section 4), each carrying `byte_start` /
`byte_end` into the input. It cannot generate text: its only output is one label per input
byte, so every quote is `input[start:end]` by construction (the "pointer" is the byte
position itself). Section 5's strict check still runs on every fact, because the producer
is not trusted (an LLM arm *can* emit a wrong quote).

### 9.2 Architecture

* The text is cut into **windows** of at most 320 bytes at newline and sentence ends,
  packed greedily (a segment longer than 320 bytes is split at spaces; a fact that straddles a
  cut is lost, and this is measured). Each window is run alone (batch 1, fixed shape), so a
  window's output does not depend on other windows' bytes or on batching.
* Per window: byte embedding + learned absolute position + a depthwise width-5 convolution,
  3 pre-LN bidirectional transformer layers (D=128, 4 heads, FFN 512), and a linear head to
  **75 byte labels**: `O`, and `B-c` / `I-c` for each of the 37 **classes** c = (predicate,
  variant): `drug_mention` x {suspect, concomitant, therapeutic}, `ae_mention`,
  `drug_ae_link` x {present, negated}, `subject_disorder` x {subject, indication}, `dose` x
  {amount, frequency}, `route`, `duration`, `time_to_onset`, `subject_age`, `subject_sex`
  and the ten item predicates x their values (22 classes). About 0.65 M parameters.
* **Decoding** is constrained Viterbi over the label lattice (`I-c` only after `B-c` /
  `I-c` of the same class), deterministic numpy float64. A span's **score** is the mean over
  its bytes of the class probability mass (`B-c` + `I-c`). Spans are trimmed of
  surrounding whitespace.
* **Abstention.** `O` is the per-byte "not reported" output. For each of the ten item
  predicates the extractor reports either the admitted fact(s) or an explicit
  `not_reported` entry carrying the best rejected candidate's score; a per-class score
  threshold (selected on validation) turns low-confidence spans into `not_reported`.
  Risk-coverage is the sweep of one extra case-level confidence threshold (the minimum
  admitted item-fact score), below which the case abstains as `low_confidence`.
* `drug_ae_link` is emitted without `args` (which drug / event it connects): the rulebook
  only needs the link's existence and polarity, so `args` resolution is out of scope for
  this phase and is not scored.

### 9.3 Training data and weighting

Only the `train` splits of `phee`, `template` and `real_naranjo`; checkpoints are selected on
the `validation` splits; `test` splits are reported once. The benchmark directory is not
read. Each batch of 32 windows draws 40 % template, 35 % PHEE, 25 % real windows (half of
the real windows contain a labelled fact, the rest are random). Reasons: the template tier
is the only source of narrative-form item labels and gets the largest share; PHEE is the only
human-annotated mention / demographics source; the real tier is the only real-text item
evidence but has 72 training documents of ~16 KB each (mostly unlabelled bytes), so it is
over-sampled toward windows that contain a labelled row.

**Partial annotation.** The tiers label different predicates, so an unlabelled byte is not
always a negative. The loss for a byte is `-log P(label in allowed set)`: a labelled byte
allows exactly its label; an unlabelled byte allows `O` plus, for PHEE, every item class, and
for real documents, every non-item class (PHEE has no item labels; the real tier has no
mention / demographics labels). Template windows are fully annotated.
Fact spans that overlap another fact (PHEE labels a drug as both suspect and concomitant;
the mined template tier nests drug and event names inside item sentences) keep the earlier
class in a fixed priority order (items first), so a nested mention inside an item span is
not learnable by this single-layer tagger; dropped counts are reported. A two-layer tagger
(items / everything else) would remove the loss and is left for a later phase.

The template tier used is the **mined** one (phrases mined from licensed real text, no
hand-written sentences); an earlier run on the hand-written template tier was discarded and
none of its numbers are reported.

### 9.4 Pipeline and verifier gate

`narrative -> Extractor -> gate -> Naranjo rulebook -> category | typed abstention`.
The **gate** admits a fact only if (1) predicate, value, polarity and attrs are in the closed
vocabulary, (2) the strict span check passes on the input bytes; it then (3) reports any item
predicate with two differing answers as a contradiction (the rulebook abstains) and (4) the
rulebook reports key-fact-missing (`temporal_sequence` or `alternative_causes`) as a typed
abstention. A rejected fact is dropped and logged, never repaired.

**Extractor interface (injected).** `Extractor.extract(text) -> list[candidate fact]` and
`DirectAnswerer.answer(text) -> category | abstain` (a direct-answer arm that skips the
rulebook). `PointerExtractor` is this phase's implementation; `QuoteJsonExtractor` adapts an
LLM that emits facts JSON with quotes (it locates the quote bytes, rejecting ambiguous or
absent quotes, and the gate verifies them). Pipeline code takes the extractor as an
argument and never constructs a backend itself (CLAUDE.md rule 16).

**Record.** One JSON per case: input sha256 and length, weights / code / pipeline /
rulebook sha256, raw candidates, gate outcome, admitted facts with spans, item states, the
rulebook trace (answers, score, interval, abstention), the decision, any signed overrides,
numerics, and a self hash. `verify_record.py` re-checks a record with no trust in the
producer; `negative_controls.py` tampers with records, weights, code and input and asserts
rejection.

### 9.5 Metrics (held-out `test` splits, per tier)

1. Per-predicate span precision / recall / F1, **exact** (same bytes, predicate and
   variant) and **overlap** (one-to-one matching on any byte overlap, same predicate and
   variant). `drug_mention` is additionally scored value-agnostic.
2. **Naranjo item accuracy** (template, real): predicted item answer vs gold answer.
3. **Category right / wrong / abstain** against the gold category computed by the rulebook
   from the gold facts (for real documents, with subject facts added, since that tier does
   not label mentions; the authors' own stated total is reported alongside); selective
   accuracy and the risk-coverage curve.
4. **Citation validity** (fraction of emitted facts that pass the strict check; 1.0 by
   construction, shown rather than assumed).
5. **Error split:** a wrong or abstained category is attributed to the extractor if the
   rulebook on gold facts gives the gold category (by definition), and the rulebook
   ceiling is stated separately (rulebook on gold facts vs the gold category = 100 % by
   definition; the split instead reports how many wrong answers come from missed vs false
   vs mis-valued facts).
6. **CPU cost:** parameters, training wall time, inference ms per document, peak RAM.
7. **Replay:** two inferences, identical record hashes; two trainings from the same
   seed, identical weights sha256.

### 9.6 Correction locality

A signed local override (an added, dropped or re-valued fact keyed by input sha256 and byte
span, or a phrase rule keyed by exact bytes) is applied through the gate. Its **blast
radius is predicted from the pool's bytes before recomputation** and checked against the
recomputed records. Compared with a short fine-tune of the same model on the corrected
window: how many other outputs change, how many correct become wrong.

### 9.7 Success criteria (stated before running; failure is reported, not hidden)

* citation validity = 1.0 and replay bit-identical (hard requirements);
* verifier rejects every negative control (hard);
* template test: item span F1 >= 0.9 and category right >= 0.85 of answered (an
  in-distribution generator; a miss means the tagger is broken);
* PHEE test: `ae_mention` / `drug_mention` span F1 (overlap) >= 0.6;
* real test: reported honestly; no numeric bar, because 18 documents give wide intervals.
  The expected failure is narrative-only items on real text (the real tier's gold is the
  Naranjo table the authors printed); this is measured by deleting the table from the test
  documents.

### 9.8 Non-goals

No LLM arm, no benchmark, no WHO-UMC scoring in this phase, no `drug_ae_link` args.

### 9.9 Divergences from this spec

* Trained 4500 steps (not a longer schedule) because the box was shared and a mid-run data change
  (the mined template tier) forced one restart; checkpoints every 500, step 4000 selected on validation.
* Per-class score thresholds were tuned in two groups (item / other), not per predicate.
* Span metrics are scored per tier on the classes the tier labels (template: all; PHEE: all but items;
  real: items only); real-document categories use gold facts plus three synthetic subject facts.
* `drug_ae_link` carries no `args`. Nested gold spans are dropped (7351 of the template train facts);
  see FINDINGS for the consequence (mention recall, `no_subject` abstentions).
* Success bars: hard requirements met (citation validity 1.0, bit-identical replay, all negative controls
  rejected). The template item-F1 bar (>= 0.9) is NOT met on test (item micro-F1 reported in FINDINGS), and the PHEE
  `ae_mention` / `drug_mention` overlap-F1 bar (>= 0.6) is NOT met.

## 10. Phase 2b: extractor v2 (two label layers)

Written before the v2 code, like section 9; the numbers are in `extractor/FINDINGS.md` and any
divergence is listed in 10.9. Everything section 9 says still holds unless this section changes it.

### 10.1 Why

v1 puts one label on each byte. The mined template tier nests drug and event names inside
Naranjo item sentences ("... after **amoxicillin** was stopped the **rash** resolved ..."), so
v1's priority rule (items first) dropped 7,351 gold template-train facts, mostly
`drug_mention=suspect`. The tagger could not learn the subject facts that live inside item
sentences, and 60 of 157 template test documents abstained `no_subject`, the largest single
loss of coverage. On the final template tier (`template.jsonl.gz` sha256 `85ac989c...`),
**every** dropped fact is a cross-layer overlap (an item span containing a non-item span):
7,351 in train, 416 in test, 0 overlaps among item facts and 0 among non-item facts.

### 10.2 Architecture: one encoder, two label layers

* The encoder is v1's (section 9.2): 320-byte windows run alone (batch 1, fixed shape), byte
  embedding + learned position + depthwise width-5 convolution, 3 pre-LN bidirectional
  transformer layers (D=128, 4 heads, FFN 512). About 0.68 M parameters, CPU only.
* Two linear heads read the same final hidden state:
  * **layer A, items:** 45 labels, `O` and `B-c` / `I-c` for the 22 item classes
    (the ten Naranjo item predicates x their values);
  * **layer B, everything else:** 31 labels, `O` and `B-c` / `I-c` for the 15 other classes
    (`drug_mention` x 3, `ae_mention`, `drug_ae_link` x 2, `subject_disorder` x 2, `dose` x 2,
    `route`, `duration`, `time_to_onset`, `subject_age`, `subject_sex`).
* So a byte carries one label **per layer**: an item sentence and the drug name inside it
  are both representable. Class ids, the class order and the fact skeletons are v1's
  (`CLASSES`); the layer of a class is fixed by the class (items -> A, the rest -> B).

### 10.3 Gold and loss

* Gold facts are made non-overlapping **within each layer** (same priority order as v1,
  inside the layer); facts in different layers may overlap freely. On the template tier
  nothing is dropped any more; PHEE's within-layer overlaps (a drug labelled both suspect and
  concomitant: 880 train facts) are still dropped and counted.
* Partial annotation becomes per layer: a tier either annotates a layer or it does not.
  Template annotates both; PHEE annotates layer B only; the real tier annotates layer A only.
  The loss is, per layer, the same weighted cross entropy as v1 (entity bytes x3, padding
  and straddling facts ignored), averaged over the windows of tiers that annotate that
  layer; the two layer losses are summed. (In v1's terms: the allowed set of every byte of a
  layer the tier does not annotate is the whole label set, so its loss is exactly 0.)

### 10.4 Decoding, thresholds and the gate

* Each layer is decoded alone by the constrained Viterbi of section 9.2 (deterministic
  numpy float64, `I-c` only after `B-c` / `I-c` of the same class in the same layer). A
  span's score is the mean over its bytes of its class's probability mass **in its own
  layer**. Within a layer spans are disjoint; across layers they may overlap.
* Candidates are the union of both layers' spans, in a fixed order: by window, then
  (`byte_start`, `byte_end`, class). The two score thresholds of v1 map one to one onto the
  layers: `item` applies to layer A, `other` to layer B. Below-threshold spans are withheld
  and listed as in v1.
* The gate is unchanged and treats every candidate on its own (closed vocabulary + strict
  span). Overlap between an admitted item fact and an admitted mention is **not** a
  contradiction; a contradiction is still two different answers to one item predicate (which
  needs two disjoint layer-A spans). The rulebook reads item facts (layer A) and subject facts
  (layer B) exactly as before, so `no_subject` should fall wherever a mention inside an item
  sentence was the only one.
* The replay witness (`extraction.info.logits_sha256`) hashes both layers' float32 logits,
  layer A then layer B, window by window. The record format is otherwise unchanged.

### 10.5 Training

* Data: the `train` splits of `phee`, `template` (the final mined tier, sha256
  `85ac989c...`) and `real_naranjo`; nothing else. The sha256 of every data file the run
  reads is computed from the bytes read, must equal `data/manifest.json`, and is written to
  the training meta together with the manifest's own sha256.
* Hyper-parameters, batch mix (13 template / 11 PHEE / 8 real windows), seed 0, 4,500 steps,
  a checkpoint every 500 steps: all v1's, so the comparison isolates the label layers and the
  template tier.
* One pinned core (`taskset -c 0`, `nice 10`), deterministic XLA flags. The code is frozen
  before launch: `code_sha256` (hashed before step 1) must equal `code_sha256_at_end`.
* Replay: two identical full runs when the box is idle enough. Otherwise one full run (which
  also checkpoints step 150) and a replay run in a separate process with the same seed and
  schedule that stops after step 150: its weights sha256 and its batch-stream sha256 must equal
  the full run's step-150 checkpoint.

### 10.6 Evaluation (same held-out protocol)

Checkpoint and the two thresholds are selected on the `validation` splits only (section 9's
rule: mean of template item F1, real item F1 and PHEE other F1, all overlap); the `test` splits
are scored once, with the same metrics as 9.5. The comparison table puts v1 and v2 on the same
test documents and the same layered gold: v1's selected weights are re-run on the final tier's
test split (v1's own code, from git) and both arms' records are scored by v2's metrics. v1's
originally reported numbers (earlier tier) are shown beside them. No number is tuned on test.

### 10.7 Success criteria (unchanged from 9.7)

* hard: citation validity 1.0, bit-identical replay, every negative control rejected;
* template test: item span F1 (overlap) >= 0.9 and category right >= 0.85 of answered;
* PHEE test: `ae_mention` / `drug_mention` overlap F1 >= 0.6.

Expected before running: `no_subject` abstentions and template mention recall improve;
item F1 changes little (the item gold is identical); PHEE is untouched by the change and its
bar is likely still missed.

### 10.8 Non-goals

No change to the rulebook, the record schema (beyond the logits hash covering two layers),
the threshold groups, the window cutter or the training mix. No `drug_ae_link` args.

### 10.9 Divergences from this spec

* Replay: the box was not idle (a local LLM inference job used cores 1-3), so one full run plus the 150-step replay run
  was made, not two full runs. The replay matched (weights and batch stream at step 150).
* Selection used the nine checkpoints at multiples of 500, as v1; the extra step-150 replay checkpoint was set aside
  before `evaluate.py select` (it is not a candidate). Step 4000 was selected (thresholds item 0.9, other 0.5).
* `data/manifest.json` gained `aux_sha256["phee_stats.json"]` after the run (dataset-verifier follow-up); its
  `files_sha256` pins, which the run checked and recorded, are unchanged.
* The v1 row of the comparison is the committed v1 weights (trained on the earlier tier `d910a224`) run on the final
  tier's test documents, not a v1 retrained on the final tier.
* Success bars: hard requirements met (citation validity 1.0, replay, 95 negative controls). Template category right /
  answered 0.940 (met) and PHEE `drug_mention` overlap F1 0.622 (met). **Not met:** template item span F1 0.8989
  (< 0.9) and PHEE `ae_mention` overlap F1 0.550 (< 0.6). See `extractor/FINDINGS.md`.

## 11. Phase 3: local open-weights LLM comparison arms (`arms/`, dev split only)

Written before any benchmark case was run (CLAUDE.md "specs first"). Section 10 is left to the
extractor v2 work running in parallel. Numbers are in `arms/results/phase3_dev.md`; any divergence
from this section is listed in 11.13.

### 11.1 Scope and the split guard

Phase 3 runs every arm on the benchmark's **dev** split only (52 cases). The **test** split (113) is
reserved for one frozen run in phase 4. Nothing in phase 3 may run an arm on a test case, read its
gold, or print anything about it. This is enforced in code, not by care: `arms/devset.py` parses
`MANIFEST.json`, recomputes the split from the PMCID (`int(sha256(PMCID)[:8],16) % 100 < 30`; the
manifest's own `split` field is only cross-checked) and drops every test entry **before any per-case
file is opened**. The XML reader is injected and itself refuses a non-dev PMCID; a test spies on the
reader. Every hash in the chain (XML, canonical text via `benchmark/canon.py`, presentation) is
re-checked; a mismatch refuses the case.

### 11.2 The arms

| Arm | What answers | Abstains when |
|---|---|---|
| `majority` | always `probable` (dev majority, 38/52) | never |
| `v2` (ours, primary) | extractor v2 (section 10; `extractor/weights/extractor_v2_step4000.npz`, thresholds item 0.9 / other 0.5 from its validation selection) -> gate -> rulebook | rulebook's typed reasons (`no_subject`, `contradiction`, `key_fact_not_reported`) |
| `v1` (ours, reference) | the PR #21709 extractor (`extractor/weights/v1/extractor_step4000.npz`, v1's own code at git c18254ff7df, thresholds item 0.9 / other 0.2), run by `arms/v1_dev.py` in its own process | same |
| `qwen-A`, `phi-A` | the model, asked for the category directly | the model's top option is `abstain`; or a malformed record |
| `qwen-B`, `phi-B` | the model fills ten Naranjo answers with verbatim quotes -> `QuoteJsonExtractor` -> gate -> rulebook | `malformed_output` (strict parse failed), else the rulebook's typed reasons |

Models (same pinned files as ADJ105, `adj105-.../training/MODELS.md`): Qwen3-8B Q4_K_M
(Apache-2.0, sha256 `d98cdcbd03e17ce47681435b5150e34c1417f50b5c0019dd560e4882c5745785`) and Phi-4-mini-instruct
Q4_K_M (MIT, sha256 `88c00229914083cd112853aab84ed51b87bdf6b9ce42f532d8c85c7c63b1730a`), run with llama-cpp-python 0.3.16 on the CPU. Both models were released
before the benchmark's 2026-07-01 publication cutoff, so they cannot have seen these papers. No cloud
or Claude model is an arm or is called by any arm.

Pre-registered secondary analysis (not an arm, not frozen for test): `<model>-B-firstocc`, the same
recorded mode-B outputs with an *ambiguous* quote (one that occurs more than once) pinned to its first
occurrence instead of rejected. It measures how much of mode B's abstention is the uniqueness rule.

### 11.3 Input and question

Each arm sees the **presentation** (the curated case narrative; no title, abstract, discussion or
the authors' assessment sentences; README of `benchmark/`). The LLM arms are also told the question:
the manifest's `suspect_drug` and `adverse_event` strings (the question, not the answer). The
extractors (v1, v2) are not given them (it has no input for them; its rulebook needs only that some drug and
event were mentioned).

### 11.4 Prompts (written by Claude as instructions; frozen by sha256)

Files in `arms/prompts/`: `system.txt` (role, the Naranjo table with points and banding, a note that
the narrative has been cut, and the full instructions of both modes), `user_head.txt` (drug, event,
report between `<<<` and `>>>`), and the one-line `task_a.txt` / `task_b.txt` that select the mode. The chat wrappers (`llm_arms.CHAT_FORMATS`, transcribed from each GGUF's
template; Qwen3 in its non-thinking rendering with an empty think block) and the mode-B JSON schema
are hashed with them into one `bundle` sha256. The runner refuses to run when the live bundle does not
match `--expect-prompts`. That option defaults to the bundle recorded in `arms/prompts/FROZEN.json`, never
to a value recomputed from the live files. The scorer keeps only run records that carry that bundle.
Neither check can be skipped, but an explicit `--expect-prompts SHA` replaces the expected value, so the authority is whoever chooses that argument: phase 4 must use the default (`FROZEN.json`) and `freeze.py verify`, which compares `FROZEN.json` with the reviewed freeze. The prompts may change only before the full dev run (the 5-case pilot is a cost
measurement); after that they are frozen for both the dev run and phase 4.

Layout: system (identical for every case, so evaluated once per model run), then the shared user head
(drug, event, report), then the one-line mode selector. Modes A and B of one model run back to back on
a case, so the report is evaluated once per model (KV-prefix reuse).
Template control tokens are tokenized as specials; every other segment (instructions, names, report)
is tokenized with `special=False`, so report text cannot inject a control token.

Mode B asks for `suspect_drug_quote`, `adverse_event_quote` and, for each of the ten Naranjo questions,
`{"answer", "quote"}` with the rulebook's closed values plus `not_reported`. Rules in the prompt: quotes
are verbatim, one phrase or sentence, occur exactly once (quote more of the sentence otherwise),
`not_reported` with `""` when the report is silent, and report-only answers (also for question 1).
Mode A allows general literature knowledge for question 1 only and asks for the category or
`abstain`.

### 11.5 Decoding

* Common: seed 106, `n_ctx` 8192, `n_threads` = `n_threads_batch` = 3, `n_batch` = `n_ubatch` 2048; process pinned to
  cores 1-3 with `taskset -c 1-3 nice -n 10` (core 0 runs the v2 training job).
* **Mode A: option scoring.** After the forced assistant prefix `{"category": "` the total
  log-probability of each option string (definite, probable, possible, doubtful, abstain) is computed
  token by token. Answer = arg-max (ties: earlier option); confidence = its probability renormalised over
  the five options. Deterministic; no sampling.
* **Mode B: greedy, grammar-constrained.** The JSON schema in `parse.schema_b()` (fixed keys in fixed
  order; closed answer lists; `not_reported` forces `""`, any other answer forces a non-empty quote; every
  quote at most 300 characters) is compiled to a GBNF grammar. Temperature 0, top_k 1, top_p 1, min_p 0,
  repeat_penalty 1.0, max 1200 new tokens. A completion cut by the token cap is invalid JSON and therefore
  an abstention.

### 11.6 Context handling (stated before running)

If the mode-B prompt plus 1200 output tokens plus a 32-token margin exceeds 8192 tokens, the report is
cut to the longest **head** that fits, at a whitespace boundary, and `\n[... report truncated ...]`
is appended. Both modes see the same text. No chunking. Quotes are verified against the full
presentation (the truncated text is a prefix of it). Every record carries `truncated`, and the number
of truncated cases is reported per model.

### 11.7 Untrusted output, the gate, abstention

Model output is untrusted. `arms/parse.py` caps it at 16,000 characters, parses it with `json.loads`
(duplicate keys, NaN/Infinity and over-deep nesting refused, `RecursionError` caught), and requires the
exact schema shape (exact key set, closed answers, string quotes within the cap). Anything else is the
typed abstention `malformed_output`: never a crash and never a guess. Nothing is ever evaluated or
executed. A valid mode-B object becomes candidate facts: `drug_mention` (value `suspect`) from
`suspect_drug_quote`, `ae_mention` from `adverse_event_quote`, and one item fact per answered question.
These go through the existing `pipeline.QuoteJsonExtractor` (locates each quote in the input bytes and
rejects an absent or ambiguous one), then the verifier gate (closed vocabulary; strict byte check of
section 5), then the Naranjo rulebook with its abstentions (section 6.2). An item whose quote fails is
dropped (becomes `not_reported`), never repaired.

Consequence, stated in advance: Naranjo question 1 (previous conclusive reports) is answered from the
literature, which the narrative-only presentation rarely contains. Mode B and the extractors will usually score it
`not_reported` (0 points), while authors usually give +1. This biases rulebook totals down by up to 1
point relative to the authors and is reported in the score-error metric.

### 11.8 Metrics

All on the dev cases each arm ran; also on the set of cases common to every arm.

* right / wrong / abstain; **coverage** = answered / n; **selective accuracy** = right / answered;
  **accuracy (all)** = right / n (abstain counts as not right). 95 % Wilson intervals throughout.
* **Majority baseline:** every arm is shown next to `majority`; the paired difference in accuracy (all)
  vs `majority` with a 95 % paired percentile bootstrap (10,000 resamples of cases, seed 106); and the
  majority's accuracy on the cases the arm chose to answer (selective accuracy is only informative
  against that).
* **Per category:** for each gold category, n / right / wrong / abstain and recall with a Wilson
  interval; the confusion table; **balanced recall** (mean per-category recall over the gold categories
  present; majority = 1/3).
* **Risk-coverage:** a curve for arms with a confidence (mode A: renormalised option probability; `v1` / `v2`:
  the weakest admitted item-fact score); a single point for mode B.
* **Citation validity (mode B):** admitted / emitted quoted facts, pooled, with the rejection reasons
  (`quote_absent`, `quote_ambiguous`, `span_not_input_bytes`, vocabulary); and the number of
  `malformed_output` cases. For `v1` / `v2` it is 1.0 by construction.
* **Score error** (mode B, `v1`, `v2`): |rulebook total - author total| where the author stated a total.
* **Cost:** wall seconds per document, prompt tokens (total and evaluated after KV reuse) and generated
  tokens, model load time; for `v1` / `v2` CPU seconds per document, parameters and peak RSS. Mode A runs first
  on a case and pays the shared report evaluation; mode B's prompt time is only its task tail.
* **Replay:** every decision is recomputed from the recorded raw outputs by `arms/score_dev.py`; the
  sha256 of the per-case decision file is reported and must reproduce.

52 cases give wide intervals (a Wilson interval on 38/52 is about +-12 points). Differences between arms
of a few cases are not evidence; the report says so.

### 11.9 Cost budget and scope cuts (decided by the pilot, stated before it)

A pilot on 5 dev cases (the first 5 of the seeded order sha256(`adj106-phase3-order:` + PMCID)) measures
seconds per document per arm. If the full run of all four LLM arms on the 52 dev cases is projected
above about 10 hours, scope is cut in this order and the cut is reported: (a) longer prompt-eval batch and
better context packing; (b) Phi on all of dev, Qwen on the first N of the same seeded order; (c) drop
Qwen mode A. The pilot cases are part of the full run (same prompts, same code).

### 11.10 Runs and records

`arms/run_arms.py` appends one fsync-ed JSON line per (case, model, mode) and skips lines already
present with the same prompt bundle and model sha256, so a killed run resumes. Each line carries the
raw completion (mode B) or the option log-probabilities (mode A), token counts, timings, the report
sha256, `truncated`, the sha256 of the exact prompt token list, and a provenance block (model repo,
revision, file, sha256, licence; prompt shas; decoding parameters; llama-cpp-python version, its sdist
sha256 and `llama_print_system_info()`; CPU affinity and nice value). `arms/results/phase3_dev_raw.jsonl`
commits, per record, the sha256 of the raw output, the token counts and timings, never the raw text: a
mode-B completion quotes the case report, and the repository's benchmark content policy
(`code/specs/data/BENCHMARK-CONTENT-POLICY.md`) keeps benchmark item text out of git. The full raw lines
stay in scratch. Hashes in committed files are full 64-hex digests (the content guard rejects shorter hex
prefixes that look like item IDs).

### 11.11 Freeze for phase 4

`arms/phase4_freeze.json` records, before any test case is touched: the prompt bundle and per-file
sha256, the chat formats, the mode-B schema, the decoding parameters, the model files and sha256, the
llama-cpp-python version, the `v2` (and reference `v1`) weights sha256 and thresholds, and the sha256 of every code file on
the path (arms, pipeline, rulebook, extractor core, canon, and `freeze.py` itself). Phase 4 may change
exactly one thing: the split predicate that selects cases (a separate, reviewed test loader). Phase 3 does
not run test.

Writing and checking the freeze are separate, deliberate steps (`reproduce.sh` does neither):

* `freeze.py write OUT --dev-results results/phase3_dev.json` refuses to replace an existing file unless
  `--force-new-freeze` is given, and verifies what it wrote.
* `freeze.py verify phase4_freeze.json --model-dir MODELS --v1-dir V1_EXTRACTOR_DIR` (the function
  `freeze.verify_freeze`) recomputes every recorded value and raises on any difference. It covers:
  * the prompts (also against `prompts/FROZEN.json`), the chat formats, the A prefix and schema_b;
  * the parse limits and decoding parameters;
  * the model pins and, with `--model-dir`, the GGUF bytes (hashed in 1 MiB chunks);
  * every code and selector sha256;
  * the v2 and v1 weights (file bytes, and the parameter digest recomputed from the `.npz` arrays),
    train_meta and thresholds. `thresholds.json` must agree with `score_dev.V2_THRESHOLDS`;
  * with `--v1-dir`, v1's code;
  * the dev results and decision files the freeze refers to, and the freeze file's own digest.

  A check that cannot run (no `--model-dir`, no `--v1-dir`, no `llama_cpp`) is listed as not checked,
  never as passed, and the CLI then exits 3 unless `--allow-partial` is given. Called as a function,
  `verify_freeze` raises on a partial check unless `allow_partial=True`. A changed selector is an error
  unless it now hashes to the exact, pre-reviewed sha256 given with `--expect-selector`. The CLI always
  checks the files next to `freeze.py` (no `--root`, so a pristine copy cannot vouch for a tampered
  checkout) and prints the root and freeze path it checked. **Phase 4 calls `verify_freeze` first**,
  before it loads a model or opens a case, and must also check that `phase4_freeze.json` is the
  reviewed, committed file (the freeze is anchored by git: its own sha only detects edits after writing).
* `test_arms.py` holds the negative controls. One changed byte in a prompt, a code file, the thresholds,
  train_meta, the decision file or the freeze itself is refused, and the untouched freeze verifies.

### 11.12 Expectations (stated before running; reported whatever happens)

* The majority baseline is strong (73 % accuracy on dev) and no arm is expected to beat it with a
  bootstrap interval excluding zero on 52 cases.
* Mode B is expected to abstain often: the gate drops paraphrased or non-unique quotes, and a missing
  `temporal_sequence` or `alternative_causes` makes the rulebook abstain.
* `v1` is expected to abstain on most cases (phase 2 found low item recall on narrative-only real text).
  (No expectation was written for `v2` before the LLM run; see 11.13.)
* Mode A is expected to answer almost always and to over-predict `probable` and `definite`.

### 11.13 Divergences from this section

* **Pilot-driven prompt packing (scope cut (a)).** The first pilot (prompt bundle `a4282a27...`) ran with each
  mode's long instructions in its task file, so every case re-evaluated ~600 instruction tokens for mode B.
  With the v2 training job and other sessions sharing the box, Phi-4-mini mode B took ~450 s per case
  (1.1 generated tokens/s), projecting far beyond 10 hours. Its 1.5 cases of output were discarded unscored.
  Both modes' full instructions moved into `system.txt` (identical for every case, so evaluated once per
  run); the task files became one-line mode selectors; `n_batch` 512 -> 2048. The second pilot (bundle
  `b020f592...`, frozen in `arms/prompts/FROZEN.json` and committed before the full run) projected about
  6 hours for all four arms, so cuts (b) and (c) were not needed. The instructions' wording is unchanged
  except that "{drug}" / "{event}" inside the moved text became "the suspect drug" / "the adverse event"
  and the mode-A sentence order was kept.
* **Post-hoc diagnostic added:** `category_if_forced` (the rulebook's band with abstention switched off) is
  reported for `v1`, `v2` and mode B as a labelled diagnostic, because both abstain on most cases. It is not an
  arm and not frozen.
* **Raw outputs are not committed** (11.10 first said: committed for redistributable licences). The
  repository's benchmark content guard forbids benchmark item text in committed files, and quotes are item
  text; only hashes, token counts and timings are committed.
* `score_dev.py` was exercised once on the 5 pilot cases as a code check before the full run; those
  numbers were not used for any decision (the prompts were already frozen).
* **Extractor v2 became the primary arm after the LLM runs.** Extractor v2 (section 10, PR #21722) merged
  while the LLM arms were running. On the coordinator's instruction it is scored on the same 52 dev cases as
  our primary arm, with the thresholds from its own validation selection (item 0.9 / other 0.5); v1 is kept
  as a reference row. v1's code cannot load in v2's `extractor/`, so `arms/v1_dev.py` imports v1's code from a
  `git archive` of c18254ff7df (as `extractor/v1_baseline.py` does). Neither extractor was tuned on dev, and
  the LLM arms, prompts and decoding were not changed.
* **Freeze enforcement hardened after a security review (no decision changed).**
  * `--expect-prompts` now defaults to `prompts/FROZEN.json` in `run_arms.py` and `score_dev.py` and
    cannot be skipped. Before, it was optional, and `reproduce.sh` recomputed the expected value from the
    live prompts, which compared the prompts with themselves.
  * `reproduce.sh` no longer writes the freeze. `freeze.py` gained `verify` and an overwrite guard (11.11).
  * `parse.parse_b` now refuses a quote that has no UTF-8 form, returning `bad_quote:<key>`. Such a quote
    is a lone UTF-16 surrogate, e.g. from a `\ud800` escape; before, it crashed the scorer instead of
    becoming `malformed_output`. `parse_b` also refuses a number that overflows to infinity.
  * `devset.py` hashes `benchmark/canon.py` and checks it against the manifest pin before it executes
    those same bytes.
  * `v1_dev.py` imports `devset` before v1's directory is on `sys.path`, and checks where `devset` and
    `pipeline` were loaded from.
  * `reproduce.sh` makes WORKDIR an absolute path and refuses one inside the repository.

  Re-scoring the recorded outputs gives a byte-identical `phase3_dev_decisions.jsonl` (sha256
  `8fa2c13a894210d8ac7259c08c760591caf8cb7e4fded0a077565fb276ae6fcf`). The code shas changed, so
  `phase4_freeze.json` was regenerated once, deliberately, with `--force-new-freeze`.

### 11.14 Decision: phase 4 on hold

Phase 4 (the one-shot test run) is **not** being run now. The dev results say why:

* On dev, our extractors abstain on 51 of 52 cases, v2 and v1 alike, nearly all with "key fact not
  reported" (`key_fact_not_reported`: all 51 for v2, 49 of 51 for v1). Each answers one case, and gets it
  wrong.
* The v2 extractor admits a `temporal_sequence` fact (Naranjo question 2) in only 4 of the 52 real case
  narratives. The rulebook cannot answer without it.
* No LLM arm beats the majority baseline. The best, `qwen-A`, is right on 35 of 52 against majority's 38
  (difference -5.8 points, paired bootstrap 95 % CI -15.4 to +3.9).

The test split can be used once. Running it now would spend it on an arm that dev already shows is broken.
So phase 4 waits until the extractor's recall on real case narratives is fixed (using training and
validation data, never the test split). The freeze will then be regenerated with
`freeze.py write ... --force-new-freeze`, because the new code and weights are a deliberate change. It will
be checked with `freeze.py verify` before any test case is opened. Until then `phase4_freeze.json` records
the phase-3 state, and verifying it is how a later change is detected.

## 12. Phase 2c: real-narrative silver span labels (`training/silver/`, tier `real_silver`)

Written before any of its code, data or runs (CLAUDE.md "specs first"). Section 11 (the phase-3 LLM arms, dev split
only) lives on the `adj/106-arms` branch; this section only *uses* its dev numbers as the motivation and its
`arms/devset.py` split guard for one diagnostic run (12.9). The numbers this phase produced are in
`extractor/FINDINGS.md` and `training/DATASET.md`; any divergence from this section is listed in 12.12.

### 12.1 Why

On the 52 benchmark **dev** cases (section 11), extractor v2 abstains on 51, nearly all `key_fact_not_reported`; it
finds `temporal_sequence` in 4 and `alternative_causes` in 9, and its Naranjo totals run about 5.7 points below the
authors'. On the real tier's own test documents with their tables deleted it answers 0 of 17 (section 10). The cause is
the training data: the template tier is short mined sentences, PHEE has no item labels, and the real tier labels only
the printed Naranjo **table** rows. Worse, the real tier trains every narrative byte of its 72 documents as layer-A `O`,
i.e. as "not evidence", including the very sentences that state the dechallenge or the time course. Nothing teaches the
extractor where Naranjo evidence sits in real case-report prose.

### 12.2 Documents, gold answers and the benchmark wall

* **Documents.** Europe PMC open-access articles, first published before 2026-07-01, case-typed, with a CC BY or
  CC BY-SA `<license>` in the XML itself (`extract_real.licence_ok`; NonCommercial / NoDerivatives refused). Sources:
  the existing fetch (613 candidates, 602 XML cached) plus new searches run by `silver/fetch_silver.py`, which reuses
  `fetch_real.get` / `fetch_real.search` unchanged (one request start per 0.7 s, 8 MB cap, XML guards before parsing,
  a generic User-Agent) with these queries: `"Naranjo" AND "case report"`, `"Naranjo" AND ("case presentation" OR
  "case description")`, `"Naranjo" AND "rechallenge"`, `"Naranjo" AND "dechallenge"`. Raw XML stays in scratch.
* **Gold item answers** come only from the report: `extract_real.extract_doc`, unchanged (exactly one Naranjo item
  table, answers stated in the rows, the authors' printed total equal to the recomputed one). An item yields an answer
  exactly where the real tier would emit a fact. Prose-only item statements are not parsed (section 7's reason).
* **Benchmark wall** (`silver/leakage.py`), applied before the local model sees a document, for dev **and** test
  cases: (a) the PMCID is in `benchmark/MANIFEST.json` (only its `pmcid` and `doi` fields are read) or names a file in
  the benchmark XML cache; (b) the case-folded DOI equals a manifest DOI or a DOI in a cache XML; (c) the normalised
  title (lower-case alphanumeric words) equals a cache XML's title; (d) near-duplicate text: the word 8-gram shingles
  of the candidate's canonical text against those of every cache XML's canonical text (`canon.canonicalize`); a
  candidate sharing >= 5 % of either side's shingles with one cache document is excluded. Nothing read from the cache
  is printed or committed: only counts, and the sha256 of the sorted PMCID / DOI / title exclusion sets. (a) and (b)
  are re-checked by the verifier from the committed manifest; (c) and (d) need the cache and are reported as counts.

### 12.3 The text

`text = canon_tables.redact(canon.canonicalize(xml))`: the benchmark's own canonicalisation rules (title, abstract and
body; no tables, figures or back matter) with author e-mails redacted. Every table of the article, the Naranjo table
included, is absent **by construction**, so a quote cannot come from a table, and the text has the shape of the
benchmark's canonical text. (The real tier's text, `canon_tables.canonicalize`, keeps the tables; the gold answers are
read there.)

### 12.4 The local model points at evidence; it writes nothing

* Qwen3-8B Q4_K_M (Apache-2.0, sha256 `d98cdcbd03e17ce47681435b5150e34c1417f50b5c0019dd560e4882c5745785`, the file
  section 11 pins), llama-cpp-python 0.3.16, CPU only, `taskset -c 1-3 nice -n 10`, `n_threads` 3, seed 106,
  `n_ctx` 12288, non-thinking chat rendering (section 11.4), greedy (temperature 0, top_k 1, top_p 1, min_p 0,
  repeat penalty 1), at most 1024 new tokens, constrained by a JSON-schema grammar: one key per asked item, each an
  array of at most two strings of at most 400 characters.
* **Asked items** are those whose gold answer maps to a fact value. For each, the prompt gives the Naranjo question,
  the authors' answer, and what evidence for that answer looks like, and asks for the sentence(s) of the report that
  state it, copied verbatim, or an empty list. The prompt files (`silver/prompt/`) are instructions written by Claude
  (allowed by the owner's rule); they are hashed into a bundle sha256 that every output line carries, and they may
  change only before the full run (the pilot is a cost and format check).
* A report too long for the context is cut to the longest head that fits, at whitespace (section 11.6); the output
  line records `truncated`.
* Every output line (the raw completion, token counts, timings, the prompt-token sha256, the model and prompt
  hashes) is appended to a scratch file and copied, unchanged, into `training/data/real_silver_llm.jsonl` (pinned in
  `data/manifest.json` `aux_sha256`), so the verifier can bind every label to the output that pointed at it. A raw
  completion holds the model's JSON and quotes of CC BY / CC BY-SA text, never benchmark text.

### 12.5 Acceptance of a quote (deterministic, `silver/build_silver.py`)

A quote `q` the model gave for item (predicate, gold value) becomes a fact if and only if:

1. the completion parses strictly (one JSON object; duplicate keys, NaN and over-deep nesting refused; exactly the
   asked keys; arrays of strings) - else the whole document yields nothing (`malformed_output`);
2. `q` with its outer whitespace stripped is 20 to 600 UTF-8 bytes and at least 4 words;
3. it occurs **exactly once** in the text (byte search; a second occurrence is `ambiguous`, none is `absent`);
4. it lies inside one line, and that line is not a heading (`#`);
5. it does not name the assessment itself (`naranjo`, `causality`, `who-umc`, `probability scale`, `adverse drug
   reaction probability`, or the word `score` / `scores` / `scored` / `scoring`; case-insensitive): a sentence that
   reports or discusses a score is the answer key, not evidence, and is not in the benchmark's presentation.

The fact's value is the **table's** answer, never the model's. Facts of different items may share bytes (the layer-A
resolution of section 10.3 keeps one at training time; the count is reported). A document with no accepted fact is not
emitted. The split is the real tier's: `sha256("adj106-split:" + PMCID) % 100` (15 test / 15 validation / 70 train),
so every document sits in the same split in both real tiers.

### 12.6 Record and fail-closed verification

Record: `{id: "silver-<PMCID>", tier: "real_silver", split, text, text_sha256, facts, meta, provenance}`; `meta` holds
the table's `item_answers`, `stated_total`, `computed_total`, the asked items and the per-reason quote counts;
`provenance` holds the PMCID, DOI, title, journal, pubType, date, licence text, `xml_sha256`, the canonicaliser name,
the canonical text sha256, the sha256 of the real-tier text the gold was read from, and the model / prompt / output
sha256. `training/verify_dataset.py` gains a `real_silver` branch:

* **always:** the id is `silver-<PMCID>` with a valid PMCID, pinned with its text sha256 and search metadata in
  `data/real_silver_stats.json` (itself pinned by the manifest); the date is before the cut-off; neither the PMCID nor
  the DOI is a benchmark manifest entry; the output line for this PMCID in `data/real_silver_llm.jsonl` exists, hashes
  to `provenance.llm.output_sha256` and carries the pinned model and prompt hashes; and the record is byte-identical
  (`common.dumps`) to `build_silver.build_record` re-run on the record's text, its `meta.item_answers` and that output
  line: every fact is re-derived from the model's quotes by the rules of 12.5, so a span the model did not point at,
  a moved span, a changed value or a dropped fact all fail;
* **with `--silver-xml-dir`:** the XML has no entity declaration, hashes to `xml_sha256`, its licence is CC BY /
  CC BY-SA, its index date is before the cut-off, the text is recomputed from it, and the gold answers are recomputed
  by `extract_real.extract_doc` and must equal `meta`; then the whole record recomputes;
* **without `--silver-xml-dir`** a silver record FAILS unless `--allow-unchecked-silver`;
* real markers on a silver record, silver markers on any other tier and a silver record outside
  `real_silver.jsonl.gz` fail; the set of silver ids must equal the stats'.

### 12.7 Silver precision (measured, not assumed)

A seeded sample (sha256 order, 150 facts or all if fewer) is checked by the two deterministic classifiers already in
the tree, neither of which saw the model's output: B = `llm_synth/ls_checks.classify_item(predicate, quote)` and
A = `phrasebank/cues.classify(quote)`. Per fact: **confirmed** (B returns the gold value), **contradicted** (B returns
another value of the item), **silent** (B finds no cue). Reported: confirmed / n as a lower bound on precision,
contradicted / n as an estimate of clear errors, A's verdicts beside B's, and v2's agreement (v2 admits an overlapping
layer-A span of the same class). Cue grammars miss paraphrase, so "silent" is not "wrong"; no number is presented as
precision without this caveat.

**Stopping rule (stated before running).** If fewer than 40 documents yield an accepted fact, or B contradicts more
than 30 % of the sample, the phase stops before training and reports what it measured.

### 12.8 Training v2+silver

* Architecture, `adj106_core.py` (unchanged, so the same `code_sha256`), hyper-parameters, seed 0, 4,500 steps and
  checkpoints every 500 plus step 150: v2's (section 10.5). `extractor/train_silver.py` adds a fourth pool, the
  `real_silver` train split, which annotates layer A only (the real tier's annotation).
* Batch of 32 windows: template 12, PHEE 10, real 4 (2 with a table fact), silver 6 (4 with a silver fact). Fixed
  before training, not tuned.
* A `real_naranjo` train document that also has a `real_silver` train record contributes only its windows that
  contain a table fact: its narrative is the silver record's, and the same sentence must not be layer-A `O` in one
  pool and labelled in the other.
* One pinned core (`taskset -c 0`, `nice 10`), the deterministic XLA flags, data hashes computed from the bytes read
  and checked against the manifest, `train_silver.py` and `adj106_core.py` hashed before step 1 and after the last.
  Replay: a 150-step run in a separate process must match the full run's step-150 weights and batch stream.

### 12.9 Selection and evaluation

* Checkpoint and thresholds are chosen on the **validation** splits only: maximise the mean of template item F1,
  real item F1, PHEE other F1 and silver item F1 (overlap); the item threshold is tuned on template + real + silver
  validation pooled.
* **Test, once** (v2 and v2+silver on the same documents): template, PHEE, real, real with tables deleted (section 10),
  and the **silver test slice**: span recall / precision (overlap) against the silver spans, item answers against the
  table gold, category right / wrong / abstain against the rulebook on the table answers plus the three subject facts
  (as the real tier), abstention reasons, how often `temporal_sequence` / `alternative_causes` are found, and the
  rulebook total minus the authors' printed total.
* **Benchmark dev diagnostic, once**, after selection and test: v2 and v2+silver on the 52 dev presentations through
  `arms/devset.py` (split guard: test entries are dropped before any per-case file is opened). Reported as a
  diagnostic; no choice depends on it. The benchmark **test** split is never touched.

### 12.10 Budget

A 10-document pilot (the first 10 of the seeded order `sha256("adj106-silver-order:" + PMCID)`) measures seconds per
document. The full run is capped at about 8 hours of model time: if the eligible documents would take longer, the first
N of that seeded order are run and the cut is reported.

### 12.11 Expectations (before running)

Silver precision by the cue check: confirmed well under 100 % (paraphrase), contradicted low. With silver training:
more `temporal_sequence` / `alternative_causes` found on narrative text and fewer `key_fact_not_reported` abstentions
on the silver slice, real-tables-deleted and dev; template item F1 may fall slightly (less weight on template); PHEE
unchanged within noise. The silver slice and the 17 real-tables-deleted documents are small; differences of a few
documents are not evidence.

### 12.12 Divergences from this section

* **Assessment words (12.5 rule 5).** `score` / `scores` / `scored` / `scoring` were added after the 2-document smoke
  test (before the pilot and before any record was built): the smoke output quoted a sentence reporting the Naranjo
  score under a heading that did not contain "Naranjo". The prompt bundle did not change.
* **The search yield.** With the earlier queries, the four new ones bring the candidates to 1,600 (987 new); 602
  XML files were reused from the earlier fetch, 945 were downloaded and 53 could not be (HTTP 503 / 500 or read
  timeouts after the retries; not pursued). The 945 new documents added **2** eligible documents: case reports that
  print a full item table are almost all already in the earlier fetch. Two Europe PMC queries failed
  with HTTP 503 under `fetch_real.search`'s three tries; `fetch_silver.patient_search` repeats the same request
  up to eight times (same rate limit).
* **Order of the run.** The 10-document pilot and the first full pass ran on a plan frozen from a snapshot of the
  first 785 cached documents (85 eligible) while the download was still running; the 2 eligible documents of the
  completed download were then run with the final plan (`plan` over all 1,547). Every document of the final plan was
  run, so the cut of 12.10 was not needed; the model's output for a document depends only on that document.
* **The near-duplicate rule (12.2 d) is conservative.** It excluded 24 candidates. Their shared shingles are
  boilerplate (licence sentences, the questionnaire wording, journal furniture) that also recurs in at least four of our
  own candidates; the largest overlap was 11.7 %, far from a duplicate publication. The pre-registered 5 % rule was
  kept, so these 24 documents are missing from the silver tier (most are in `real_naranjo`).
* **Outcome (12.11 expectations not met).** Validation selected step 4500 (item 0.9, other 0.4). Every validation
  score except silver item F1 (0.069 against v2's 0.000) is below v2's at every checkpoint, and the held-out tests
  fell (FINDINGS, "Phase 2c"). Neither the mix nor anything else was tuned after the run. The dev diagnostic ran
  once, through a copy of `arms/` taken from commit `ce4e76d3f95` (the arms worktree had been removed), with the
  same split guard.
* **The documents are mostly the real tier's.** 82 of the 84 admitted documents are also `real_naranjo` documents
  (same split by construction); 2 are new. The silver tier is a second, narrative-only view of the same reports, not
  a larger corpus.
* **The phase-4 freeze was regenerated.** Adding `real_silver` to `training/common.py`'s `TIERS` changes a file
  that `arms/phase4_freeze.json` pins, and `freeze.py verify` reported exactly that one mismatch after the merge with
  section 11. Re-scoring dev on the merged tree reproduced `phase3_dev_decisions.jsonl` and `phase3_dev_raw.jsonl`
  byte for byte, so the freeze was rewritten deliberately with `--force-new-freeze` (only that hash and
  `freeze_sha256` changed; new `freeze_sha256` d518edd9887219de07abe299ab3b1464d73ec40c4da936f3ccc9caf44365c234).
  Phase 4 stays on hold (11.14): v2 is still the extractor of record and still abstains on 51 of 52 dev cases.
* **Security-review hardening (after the run; data unchanged).** The benchmark wall now fails closed: building it
  raises unless every benchmark case has a readable cache XML that was shingled (a missing, mistyped or partial cache
  used to leave the title and near-duplicate tests comparing against nothing), and a cache XML is shingled even when
  no title or DOI parses. `verify_dataset.py` requires the recorded wall to be whole (`unreadable` 0, one text per
  excluded PMCID, at least every benchmark case), and with `--silver-xml-dir` also refuses an article whose own XML DOI
  is a benchmark DOI. `dev_diagnostic.py` pins `arms/devset.py` by sha256 before running it and recomputes the split
  itself. Rebuilt from the same cache, the wall's fingerprint is identical to the committed one, and all 84 silver
  records still re-derive from their XML.


## 13. Phase 2d: warm-start / low-weight silver fine-tune (`extractor/train_silver2.py`)

Written and committed before any of its code or runs. Phase 2c (section 12) trained v2+silver **from scratch** with one
pre-registered mix and was worse than v2 on every held-out tier; its FINDINGS name two untested hypotheses: (a) a warm
start from v2, (b) a lower silver weight. This phase tests them, once, with at most three configurations fixed here.
Everything sections 10 and 12 say still holds unless this section changes it. The numbers go to `extractor/FINDINGS.md`
("Phase 2d") and `extractor/results/silver2/`; any divergence from this section is listed in 13.9.

### 13.1 What stays fixed

* `adj106_core.py` is unchanged (sha256 `5d39b9ba4b5d97f103b6d70d64b03b9f33d63dda49c9802abb5955406e5358ad`), so the
  architecture, labels, loss, decoding and record format are v2's. `train_silver.py` is unchanged too (phase 2c's trainer
  hash stays reproducible); `train_silver2.py` imports its pools, its covered-document rule for `real_naranjo` (12.8) and
  its sampler, and only adds the options below. No file pinned by `arms/phase4_freeze.json` changes.
* Training data: the existing train splits of `template`, `phee`, `real_naranjo` and `real_silver`, read through
  `C.load_tier` (sha256 of the bytes read must equal `data/manifest.json`). No new text of any kind.
* `real_pos_frac` 0.5, `silver_pos_frac` 0.75, optimiser `clip_by_global_norm(1.0)` + AdamW (weight decay 0.01),
  `warmup_cosine_decay` with warmup `min(150, steps // 5)` = 150 and final value 0.05 x peak, seed 0 (data stream seed
  1000): all as section 12.8.

### 13.2 The three configurations (all fixed now)

Common to C1-C3:

* **Warm start** from `extractor/weights/extractor_v2_step4000.npz` (file sha256
  `62a5a139def373027507a278f98f89068d797d3400bcc294896ac1e47f1e7505`, weights sha256
  `eae897910d978f585797a7f0530faac5e0ca96b46f36f8130fecb8ecac1cd612`). Both hashes are checked before step 1 and
  written to the training meta. The checkpoint holds no optimiser state, so AdamW starts with zero moments; the 150-step
  warmup is what keeps its first, badly scaled updates small.
* **Peak learning rate 2e-4**, one tenth of v2's from-scratch peak (2e-3). Why this value: v2's own schedule had decayed
  to about 1.6e-4 by step 4000, the checkpoint we start from, so 2e-4 makes the fine-tune's largest updates about the
  size of v2's last ones. A from-scratch peak would let the first few hundred steps undo what the warm start keeps, which
  is the 2c failure this phase is meant to avoid; a much lower rate would barely move the model in 1,500 steps. Chosen
  once, not tuned.
* **1,500 steps**, checkpoints at 250, 500, 750, 1000, 1250 and 1500 (the selection candidates) plus step 150 (replay
  only, never a candidate).

| config | mix per batch of 32 (template / PHEE / real / silver) | silver layer-A `O` labels |
|---|---|---|
| C1 | 12 / 10 / 4 / 6 (phase 2c's mix) | trained (as 2c) |
| C2 | 12 / 10 / 8 / 2 | trained (as 2c) |
| C3 | 12 / 10 / 8 / 2 (C2's mix) | **masked**: ignored by the loss |

**C3** tests FINDINGS hypothesis 1: a silver document's unquoted evidence sentences (quotes the model gave but that were
not found in the text, and items it was never asked about) are trained as layer-A `O`, i.e. as "not evidence". In C3
every layer-A label of a silver training window that is `O` is set to -1, the label `C.loss_fn` already ignores (it marks
bytes of a fact cut by the window edge), so a silver window trains only its quoted spans' `B` / `I` labels. Layer B of a
silver window is unannotated already. With 2 silver windows per batch and `silver_pos_frac` 0.75,
`round(2 x 0.75)` = 2: both silver windows of every batch contain a silver fact, as in C2. Nothing else differs from C2.
The risk is that the model fires on more prose; the real-validation guard rail below is where that would show.

All three are trained (C1, then C2, then C3) before any of their validation numbers is computed; none is changed after
another's results are seen.

### 13.3 Selection, on the VALIDATION splits only

* Every candidate checkpoint of every configuration goes through `evaluate_silver.py select` unchanged: thresholds are
  tuned per checkpoint on validation over `evaluate.GRID` (item threshold on template + real + silver validation pooled,
  other threshold on template + PHEE), giving template item F1, real item F1, PHEE other F1 and silver item F1 (all
  micro overlap F1).
* **v2's reference values** are v2 put through the same command (phase 2c ran it: thresholds item 0.9 / other 0.5):
  template item F1 **0.9032** (0.903162...), real item F1 **0.7692** (0.769230...), PHEE other F1 **0.5175**
  (0.517475...), silver item F1 **0.0000**. Phase 2d re-runs it; the re-run must reproduce these values or the phase stops.
* **Guard rails**, each checked against the unrounded v2 values: template item F1 >= v2 - 0.02 (0.8832),
  real item F1 >= v2 - 0.02 (0.7492), PHEE other F1 >= v2 - 0.03 (0.4875).
* **Primary metric:** silver validation item F1. A configuration's candidate is its guard-rail-passing checkpoint with
  the highest silver F1 (ties: the higher mean of the four numbers, then the earlier step). A configuration **passes**
  if that candidate's silver F1 is at least v2's + 0.05 (so >= 0.05).
* If several pass, the one with the highest candidate silver F1 is **selected** (ties: mean of four, then C1 < C2 < C3).
  Only the selected configuration ever sees a test split.
* The rule is applied by `extractor/select_2d.py` (a pure function of the `select` outputs, unit-tested) and its output
  is committed.

The silver validation slice is small (11 documents, 38 resolved spans), so 0.05 F1 is about two spans. A pass is a
reason to look further, not evidence of a real-prose gain.

### 13.4 Stop rule

If no configuration passes, the result is **negative**: no test split is scored, no weights are committed, and the
benchmark dev diagnostic is **skipped** (v2's dev numbers are already in sections 11 and 12 and nothing new would be
measured). FINDINGS records "negative" and recommends that phase 4 proceed with v2 as the extractor of record.

### 13.5 If a configuration passes

* **Test, once**, for the selected configuration only: `evaluate_silver.py test WEIGHTS THRESHOLDS OUT arm base,silver`
  (template, PHEE, real, real with tables deleted, silver test slice), beside v2's committed test numbers
  (`results/test.json`, `results/silver/test_v2_silver_slice.json`; v2 is not re-scored). Also the memorisation check of
  phase 2c (`evaluate_silver.py silver-precision` on the 150-fact sample, split by train vs held-out).
* **Benchmark dev diagnostic, once**: `extractor/dev_diagnostic.py` with its default `--arms-dir` (it pins
  `arms/devset.py` by sha256 and recomputes the split) for v2 and the selected configuration. Aggregates only; nothing is
  chosen from it. The benchmark test split is never touched.
* The selected weights are committed under `extractor/weights/silver2/`. Whether they replace v2 as the extractor of
  record is a later decision, not this phase's.

### 13.6 Training, determinism and budget

* One process per run on one pinned core: `taskset -c 0 nice -n 10`, the deterministic XLA flags of `adj106_core`.
  `adj106_core.py`, `train_silver.py` and `train_silver2.py` are hashed before step 1 and after the last; the training
  meta records the configuration, the init hashes, the data hashes and the batch-stream hash.
* **Replay:** a separate 150-step run of the same schedule must reproduce the full run's step-150 weights and batch
  stream bit for bit. It is run for the selected configuration; if none passes, for the configuration ranked first by
  13.3's cross-configuration order without the 0.05 bar (C1 if no checkpoint meets the guard rails), so the trainer's
  determinism is shown either way.
* Budget: at most about 5 hours of training in total (one 4,500-step run took 90 minutes, so a 1,500-step run should take
  about 30).

### 13.7 Expectations (before running)

With a low learning rate the warm start should keep template, real and PHEE validation close to v2's, so the guard rails
are probably met at the early checkpoints and become the binding constraint later. Whether silver validation F1 reaches
0.05 is genuinely uncertain: 58 training documents is little, and phase 2c's from-scratch model reached only 0.069 while
memorising its training documents. C3 is the configuration most likely to raise silver recall and the one most likely to
lose real-validation precision. A negative result is the more likely outcome.

### 13.8 Non-goals

No change to the architecture, the rulebook, the thresholds grid, the silver data or its acceptance rules; no new tier;
no tuning on test or dev; no fourth configuration.

### 13.9 Divergences from this section and outcome

**Outcome: negative (13.4).** No configuration has a checkpoint that meets every guard rail, so none passes, nothing was
scored on any test split, the dev diagnostic was skipped and no weights are committed. Real validation item F1 is below
its rail (0.7492) at 17 of the 18 checkpoints; the one exception (C2 step 1000, real 0.7526) misses the template rail
(0.8811 < 0.8832) and has silver F1 0. The highest silver validation F1 anywhere is 0.070 (C2 step 250, real 0.678).
v2 stays the extractor of record, and phase 4 can proceed with v2 (FINDINGS, "Phase 2d").

Divergences, all procedural; no pre-registered value changed:

* **A smoke run before the real runs.** A 20-step C3 run with the `--steps 20` override (recorded as not
  pre-registered) checked that the trainer started from the pinned v2 hashes and that the mask applied. It was not
  evaluated, and its checkpoints are not results.
* **Selection on four cores.** The four `evaluate_silver.py select` runs (v2 and C1-C3) ran at the same time, one per
  core (`taskset -c 0` to `3`), after all three trainings had finished. 13.6 pins only the training to core 0, and
  decoding is deterministic per process. The v2 re-run reproduced the pinned reference exactly, as `select_2d.py`
  requires.
* **Replay target.** No checkpoint met the guard rails, so by 13.6 the replay was of C1. It was bit-identical.
* **Committed paths.** Scratch paths in the committed `select_*.json` and meta files were replaced with `WORKDIR`.
* **Known limitation (security review, LOW; left unfixed on purpose).** `train_silver2.py`'s `pre_registered` flag
  looks only at `--mix` / `--lr` / `--steps`. A run started with `--init` from weights other than the pinned v2 file
  would still say `pre_registered: true`, although its meta does record
  `init.pinned_v2: false`, the init path and both sha256 values, so the difference is detectable. The committed runs all start from the pinned v2 file, so they are
  unaffected. The fix was written and then reverted: the committed `train_meta_C*.json` pin the trainer's sha256
  (`5b30aab0…`), and changing the trainer after the runs would make the committed results fail their own replay check.
  A later phase that edits this trainer should make a non-v2 `--init` an override.
