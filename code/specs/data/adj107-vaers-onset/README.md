# ADJ107: VAERS onset evidence, with real-narrative spans checked against structured fields

Status: **phase 0 (spec only).** No code, no labels and no model exist yet. The feasibility
numbers in section 3 come from two scratch scripts run on one year (2019). Their digests
are pinned in 3.1. Phase 1 commits those scripts with tests and must re-derive every
number in section 3 exactly; until then the numbers are **provisional**.

## 1. Why this experiment

ADJ106 ended on a data-supply limit, not a modelling one (see its sections 12 and 13). The
provenance-aware extractor v2 is reliable when it answers: template 79 right, 5 wrong and
16 abstain; real narratives with item tables 11 right, 0 wrong and 6 abstain. But it reads
only tables. On narrative-only text it got 0 of 17. Real silver labels were capped by
supply: 87 of about 1,550 candidate case reports carried a Naranjo item table, which gave
345 silver spans in total. Two fine-tuning phases on that silver (2c and 2d) were negative.

The owner's rules rule out the obvious fix. Training text may come only from:

* licensed real text;
* a permissive open-weights model run locally (Qwen3-8B, Apache-2.0; Phi-4-mini, MIT);
* the owner.

Claude writes code, prompts for local models, reviews and sample audits. Claude **never**
writes training sentences.

So the question is where to get much more *real* narrative text whose labels can be
**checked by a machine rather than asserted by a model**. The US Vaccine Adverse Event
Reporting System (VAERS) public data is one such source. Each report pairs a free-text
narrative (`SYMPTOM_TEXT`) with structured fields coded separately: the vaccination date,
the onset date, the onset interval `NUMDAYS`, the outcome flags and the coded symptom terms.

Where the narrative states a fact that a structured field also records, the two
independent records can be compared. If they agree, the span becomes a label. No model and
no human asserts it.

One year (2019) gives about **6,500 verified onset-interval spans**. All of ADJ106's real
silver came to 345 spans.

### 1.1 The question

Can a small, provenance-aware CPU extractor, trained only on real VAERS narratives with
structured-field-verified span labels, find **when** the adverse event began relative to
vaccination? Can it **cite** the bytes that say so, and **abstain** rather than guess? How
does it compare with local open-weights LLMs asked the same question?

The answer is checked against `NUMDAYS` on every held-out report that has one, including
reports with no labelled span. So the main metric needs no hand-labelled gold.

### 1.2 What this experiment does not claim

VAERS reports are **unverified**. Anyone can file one. A report means only that someone
thought an event might be related to a vaccine, and VAERS data alone cannot show that a
vaccine caused an event. This experiment's labels are about **what the text says**, checked
against **what the same report coded**. They are never about whether the vaccine caused
anything. No output of this experiment is a causality, safety or incidence claim.

## 2. Data source, terms and acquisition

### 2.1 Source

The source is the VAERS public data sets, released by year as zip files of three CSVs:

* `YYYYVAERSDATA.csv`: one row per report;
* `YYYYVAERSSYMPTOMS.csv`: coded symptom terms, five per row, several rows per report;
* `YYYYVAERSVAX.csv`: vaccines given.

VAERS is co-managed by CDC and FDA. The public data are de-identified US government data,
published for public use with a data-use guide. That guide sets out the interpretive
limits summarised in 1.2.

### 2.2 Acquisition (manual, by the owner)

The data-set site sits behind a CDN that refuses automated requests (HTTP 403 "Access
Denied"), even after the host was added to this environment's network allowlist. **We do
not work around that.** We do not spoof a browser user agent, do not use another mirror
to get past the refusal, and do not script a browser.

The owner downloads each yearly zip by hand and supplies it as a file. Code never fetches
VAERS data.

Each zip is pinned by sha256 and size in `data/MANIFEST.json`. That file holds digests and
sizes only, never data. The builder refuses a zip whose digest is not in the manifest.

| Year | File | Bytes | sha256 |
|---|---|---|---|
| 2019 | `2019VAERSData.zip` | 12.3 MB (exact size recorded in phase 1) | `76a3690ea224a69067217e694f7a39e0e045d87e2ed86168218c0e9f7051e1dd` |

More years are added only as the owner supplies them. A yearly file can be re-released
with corrections, and a re-released file is a new digest and a new manifest entry. It
never silently replaces the old one.

### 2.3 MedDRA

VAERS codes symptoms with MedDRA terms. MedDRA is licensed by ICH through its maintenance
organisation. The term strings appear in the public VAERS files, but this experiment
treats them conservatively:

* terms are used **only as match keys** against the narrative of the same report;
* no term list, dictionary, hierarchy or term-frequency table is committed;
* committed outputs carry counts only, never term strings.

Phase 3 (symptom mentions) does not start until the owner has checked whether that use
fits MedDRA's terms. The onset work in phases 1 and 2 does not use MedDRA at all.

### 2.4 Privacy and the commit policy

VAERS narratives are public and de-identified. They are still health text about real
people. Until the owner explicitly confirms otherwise:

* **committed:** code, tests, this spec, aggregate counts, digests of input files, the
  split salt, model hyperparameters, and model weights' digests (not weights; see 6.6);
* **never committed:** narrative text or quotes from it, `VAERS_ID`s, per-report labels,
  per-report predictions, or any table keyed by report.

Labels and splits are regenerated locally from the owner-supplied zip by deterministic
code. Anyone holding the same zip (same sha256) gets byte-identical labels, splits and
digests. Reproducibility comes from code plus a pinned public input, not from committed
data.

Unit tests use short structural fixture strings. They are test inputs, not training data,
and the dataset builder refuses to read anything under `tests/`.

This spec follows that policy too. It describes the sampled audit (3.4) by category, with
no quotes.

### 2.5 Host services

The builder and trainer read one owner-supplied zip and write to one output directory.
Following [the repository's capability rules](../../13-capability-security.md), reusable
code receives a reader for exactly that zip and a writer for exactly that directory. Both
are declared in `required_capabilities.json` and injected at the program boundary. Library
code never opens paths or reads the environment, clock or network.

## 3. Feasibility (2019, provisional until phase 1 re-derives it)

### 3.1 Provenance of the numbers

* Input: the 2019 zip pinned in 2.2.
* Scripts, run in isolated mode (`python3 -I`):
  * `feasibility.py`: sha256 `cd470e102237d0b7b30f4c5fc75799c00a5a6a698e1e165f1ce1148e32a8caca`;
  * `interval_agreement.py`: sha256 `6489b37784e737154f570007be14f9911ba6e4f2af4af3801cb30c17e64650cc`.
* CSVs are read as latin-1.

### 3.2 Counts

| Measure | 2019 |
|---|---|
| reports / with a narrative | 50,742 / 50,742 |
| narrative words: median (p10, p90) | 79 (11, 234); 19.4% are under 20 words |
| reports sharing an identical narrative / unique narratives | 768 / 50,201 |
| manufacturer reports (`SPLTTYPE` set) | 20,278 |
| largest vaccine type (VARZOS, recombinant zoster) | 18,708 reports; heavy manufacturer templating |
| `NUMDAYS` equals `ONSET_DATE - VAX_DATE` | 38,788 / 38,788 where all three are present |
| vaccination date: coded / quotable in text / ambiguous | 44,041 / 4,980 / 1,609 |
| onset date: coded / quotable in text / ambiguous | 40,443 / 3,887 / 1,565 |
| an interval phrase present / exactly once | 16,360 / 11,414 |
| phrase present and `NUMDAYS` coded | 11,842 |
| ...a single phrase / that phrase agrees with `NUMDAYS` | 8,558 / 5,405 (63.2%) |
| ...at least one phrase agrees / **exactly one phrase agrees** | 8,024 / **6,574** |
| coded symptom terms / in the text verbatim once / more than once | 201,971 / 30,049 / 23,502 |
| outcome flag set / outcome word in text: DIED | 198 / 157 |
| HOSPITAL | 2,063 / 894 |
| RECOVD (recovered) | 15,041 / 3,991 |

The "quotable" column counts dates that appear in the narrative as a US-style date that
matches the coded date. "Ambiguous" counts dates that could be read either day-first or
month-first.

The `NUMDAYS` identity check matters. It shows `NUMDAYS` is derived from the two coded
dates, so it is **one** structured fact, not two independent ones. Agreement between the
narrative and `NUMDAYS` is agreement between two records (free text and coded dates),
which is what 4.2 relies on.

### 3.3 What 63.2% means

Only 63.2% of reports with a single interval phrase agree with `NUMDAYS`. Many phrases
describe something other than vaccination-to-onset: a later symptom, a hospital stay, a
concomitant drug. Others give an interval the coder did not use. That is why agreement is
the label filter. A phrase becomes a label only when it agrees.

### 3.4 Audit of 30 verified labels (sampled with seed 7; read by Claude as a reviewer)

| Verdict | Count | Description |
|---|---|---|
| clean | 24 | the span states the vaccination-to-onset interval |
| partial | 3 | the span times a later symptom whose interval happens to equal `NUMDAYS` |
| wrong but coincident | 3 | the span refers to something else and its interval equals `NUMDAYS` by chance (same-day concomitant drugs ×2; recovery timing ×1) |

So 80% were clean, with a Wilson 95% interval of about 61% to 92%. All six misses lack an
onset verb or a vaccination anchor near the span. That motivates the filter in 4.2. The
filter's effect is measured, not assumed (4.4).

### 3.5 Sparse conditions

Brighton Collaboration case definitions (anaphylaxis, Guillain-Barré syndrome,
myocarditis/pericarditis, syncope) would allow a rulebook stage like ADJ106's Naranjo
stage. In 2019 the coded counts are small. With a narrative of at least 30 words there
are 120 anaphylaxis, 182 GBS, 17 myocarditis, 21 pericarditis and 714 syncope reports.
That stage waits until enough years are on hand (section 8).

## 4. Labels

### 4.1 Fact vocabulary (closed)

The vocabulary uses ADJ106's fact shape:
`{id, predicate, polarity, value, quote, byte_start, byte_end}`.
Offsets are half-open UTF-8 byte offsets into the narrative after decoding (latin-1 to
UTF-8 is recorded as a deterministic step). The quote must equal those bytes exactly.

| Predicate | `value` | Phase |
|---|---|---|
| `onset_interval` | integer days (0 = same day) plus a tolerance in days | 1-2 |
| `vax_date` | ISO date | 1-2 (secondary) |
| `onset_date` | ISO date | 1-2 (secondary) |
| `symptom_mention` | none (span only; the matching coded term stays local, see 2.3) | 3 |
| `outcome` | `died` / `hospitalised` / `recovered`, with `present` or `negated` polarity | 3 (exploratory) |

The extractor emits facts only. A deterministic resolver turns facts into the answer: the
reported onset interval in days, or **abstain**. The resolver applies the same tolerance
rules as the label check (4.2), and is the only component that does.

### 4.2 `onset_interval` labels (structured-field verified)

A span is labelled `onset_interval` only if all of these hold:

1. **Coded.** `NUMDAYS` is present, an integer of at least 0, and equal to
   `ONSET_DATE - VAX_DATE`.
2. **Phrase.** The span is a match of the interval grammar, frozen by sha256 in phase 1.
   It starts from `interval_agreement.PHRASE` in 3.1 and maps each phrase to
   (days, tolerance):

   | Phrase | Days | Tolerance |
   |---|---|---|
   | "N days after/post/following/later/from" | N | 0 |
   | "next/following day, morning, evening or night" | 1 | 0 |
   | "same day, morning, evening or night" | 0 | 0 |
   | "within N minutes/hours" | 0 | 0 |
   | "N minutes ..." | 0 | 1 |
   | "N hours ..." with N < 24 | 0 | 1 |
   | "N hours ..." with N ≥ 24 | N div 24 | 1 |
   | "N weeks ..." | 7N | 3 |

   Number words one to ten and "a" are accepted.
3. **Agrees.** `|stated - NUMDAYS| <= tolerance`.
4. **Unique.** It is the **only** agreeing phrase in the narrative. If two phrases agree,
   the report gives no `onset_interval` label and still counts for evaluation (5.2).
5. **Onset context (new, from the audit in 3.4).** Within the same sentence, either:
   * an onset verb (`developed`, `experienced`, `began`, `started`, `onset`, `presented`,
     `noticed`, `woke`) precedes or follows the span; or
   * the span is anchored to vaccination (`after`/`post`/`following` plus a vaccine word,
     `vaccination`, `injection`, `shot`, `dose`, or `received`).

   The verb and anchor lists are frozen with the grammar.
6. **Not a recovery or a drug.** No recovery word (`resolved`, `recovered`, `improved`,
   `subsided`) and no medication-administration word (`took`, `given`, `administered` when
   not followed by a vaccine word) governs the span in the same sentence.

Non-agreeing phrases are **not** negative labels. A phrase whose interval disagrees with
`NUMDAYS` may still be a correct statement about something else. Phrases are labelled
positively only. The extractor's loss treats unlabelled text as `O` under the same
masking options ADJ106 phase 2d explored, chosen on dev.

### 4.3 Date labels (secondary)

`vax_date` and `onset_date` spans are labelled where the narrative contains exactly one
date string that parses to the coded date:

* an ambiguous day/month order counts only if both readings give the coded date, or
  only one reading is a valid date;
* the counts are those in 3.2 (4,980 and 3,887 in 2019).

Dates are reported separately and are not part of the primary metric.

### 4.4 Measured label precision (pre-registered)

After the builder is frozen, Claude audits a stratified sample of **200** `onset_interval`
labels from the **train** split (seeded; the seed is committed before sampling). Strata:
manufacturer vs other report, VARZOS vs other vaccine, and phrase family. Each label is
judged clean, partial or wrong, with the categories of 3.4. Only verdict counts are
committed.

* **Gate:** the lower 95% Wilson bound on clean ≥ **0.85**, with partial counted as not
  clean.
* **One revision allowed.** If the gate fails, the filter in 4.2 step 5 or 6 may be
  revised **once**, using categories seen in this sample, and re-audited on a **fresh**
  200 labels. A second failure stops the experiment at phase 1, and the result is
  reported.

The audit is a sample review, not label writing. Claude judges an existing label and
writes no text that enters training.

## 5. Splits and evaluation design

### 5.1 Grouping before splitting

Reports are grouped before any split, so a template or a duplicate cannot straddle train
and test:

* identical normalised narratives (lower case, whitespace collapsed) form one group;
* near-duplicates are grouped by MinHash over word 5-gram shingles: 128 permutations,
  seeded, with LSH banding. Two reports are joined if their estimated Jaccard similarity
  is at least 0.8. Groups are the connected components;
* a report's **group key** is the smallest `VAERS_ID` in its group.

This matters most for manufacturer reports (20,278 in 2019, 18,708 of them VARZOS), whose
narratives often share a template. The number of groups and the size distribution are
committed as counts.

### 5.2 Split

The bucket is `int(sha256("adj107-split-v1|" + group_key)[:8], 16) % 100`:

* 0-79 is **train**;
* 80-89 is **dev**;
* 90-99 is **test**.

The salt is fixed here, before any data is split. Test is never read by training,
selection or threshold code. As in ADJ106, the evaluator loads test only behind an
explicit freeze (6.5).

Two evaluation populations are drawn from each of dev and test:

* **P-label:** reports that carry an `onset_interval` label. Gives span metrics.
* **P-all:** every report with a valid `NUMDAYS` (as 4.2 step 1), labelled or not. Gives
  the right / wrong / abstain metric on the interval value. In 2019 P-all is about 38,800
  reports in total, so about 3,900 in test.

P-all is the important one. For a report with no agreeing phrase, the correct behaviour
is usually to **abstain**. An answer that does not match `NUMDAYS` within tolerance is
**wrong**, and that is exactly the hallucination this project exists to measure.

### 5.3 Year hold-out (once two or more years exist)

When the owner supplies a second year, the later year's test bucket becomes a second test
set. That tests temporal shift: new vaccines, new templates, new reporting patterns. The
2019-only result stays as reported.

## 6. Arms, metrics and the freeze

### 6.1 Arms

The arms follow [ADJ-CPU-FIRST](../../ADJ-CPU-FIRST.md): nondeterminism at the recorded
edges, determinism in the core.

| Arm | What it is |
|---|---|
| **A (ours)** | ADJ106's extractor-v2 architecture: a byte-level pointer tagger with provenance, closed vocabulary and typed abstention. Retrained from scratch on ADJ107 train with the predicates in 4.1, then passed through the deterministic resolver and the strict span gate. |
| **A0 (rule)** | The label builder itself (the grammar, 4.2 steps 2 and 5-6) applied *without* `NUMDAYS`. If exactly one candidate phrase passes the context filter, answer its stated interval; otherwise abstain. The non-learned baseline that A must beat to justify a model. |
| **B1, B2** | Qwen3-8B and Phi-4-mini, as local GGUF files (digests pinned), CPU only and greedy. Asked for the onset interval in days **with a verbatim quote**, or `unknown`. The quote is checked by the same strict byte check; an answer whose quote fails is counted as given **without** a valid citation (6.2). Prompts are written by Claude as instructions and frozen by sha256. |
| **M (majority)** | Always answers the most common `NUMDAYS` in train (expected 0). A floor for answered accuracy at full coverage. |

### 6.2 Metrics (per arm, on dev, then once on test)

* **P-all, right / wrong / abstain** on the interval value against `NUMDAYS` (with the
  phrase's tolerance; for LLM answers given in days, tolerance 0, plus a weeks rule when
  the quote states weeks). Reported with:
  * **wrong rate on answered** (risk) and **coverage**;
  * **selective accuracy**;
  * Wilson 95% intervals.
* **Citation validity:** the share of answers whose quote passes the strict byte check.
  Arm A is 1.0 by construction; that is checked, not assumed.
* **P-label span metrics:** exact and overlap F1 of `onset_interval` spans.
* **Per-stratum breakdown:** manufacturer vs other; VARZOS vs other; narrative length
  tercile; reports with 0, 1 or more interval phrases.
* **Cost:** CPU seconds per report, peak RSS and parameter count, measured.
* **Replay:** re-running the resolver on recorded facts or completions reproduces the
  output bytes (sha256 equality).

### 6.2a Cost budget for the LLM arms (stated before any run)

A local 8B model on this 4-core CPU takes on the order of 10-30 s per report, so every
P-all report (about 3,900 per split) would cost a day per arm. The LLM arms (B1, B2)
therefore run on a **seeded subsample of 400 reports per split**, drawn from P-all with
`random.Random("adj107-llm-v1|dev")` (or `|test`) over the sorted group keys. Arms A, A0
and M are scored on the same 400 **and** on the full split. Head-to-head claims (6.4.4)
use only the shared 400. Narratives are truncated to 2,000 bytes for every arm, and the
truncation is recorded per report. If a pilot of 20 dev reports shows more than 60 s per
report for an arm, that arm's subsample is cut to 200 and the cut is recorded here.

### 6.3 Expectations (stated before any training or LLM run)

* A0 will have high coverage on P-label (it is close to how the labels were made) and a
  low but nonzero wrong rate on P-all.
* A should match A0's wrong rate and generalise past the grammar's surface forms. We
  expect, but do not promise, higher coverage than A0.
* The LLM arms will answer more often and be wrong more often. They will mostly answer
  from the dates when a narrative contains both, which is correct, but A0 and A also have
  date labels for the secondary metric.
* Most of the risk is in reports with several time expressions.

### 6.4 Success criteria (pre-registered; failure is reported, not hidden)

On the **test** P-all population:

1. **Hard requirements:** arm A citation validity = 1.0, and replay is bit-identical.
2. **Primary:** arm A's wrong rate on answered is at most **2%**, with the upper Wilson
   bound at most 3%. A wrong answer is the expensive error.
3. **Coverage:** arm A answers at least **50%** of test reports that carry a label (P-label
   ∩ test). Below that the extractor is too timid to be useful.
4. **Comparison:** arm A's wrong rate on answered is below each LLM arm's, with
   non-overlapping Wilson intervals. Otherwise "the small model hallucinates less" is not
   shown.
5. **Model value:** arm A's coverage on P-all exceeds A0's at a wrong rate no worse than
   A0's plus 0.5 points. Otherwise the rule is the better tool, and that is reported as
   the finding.

Thresholds (the gate thresholds, the `O`-masking option and the checkpoint) are chosen on
**dev only** and frozen before test.

### 6.5 Freeze and the single test run

Like ADJ106 §11.11, a `phase_freeze.json` pins:

* the manifest of the input zip;
* the grammar and the builder;
* the split code and salt;
* the extractor checkpoint digest, the decoding thresholds and the resolver;
* the LLM model-file digests, prompts and decoding settings;
* the evaluator.

The test split is read **once**, by the evaluator, under the freeze. Running on test again
needs a new pre-registration, recorded in this README, and both results are reported.

Unlike ADJ106 phase 4, this test run is **not** held for the owner. The test data are
public, every decision is pre-registered here, and the run is reproducible from the
pinned input. So the single test run follows automatically once dev is done and the
freeze is committed. The owner can stop it by saying so before then.

### 6.6 Weights

Trained weights are not committed: they are learned from health narratives, and the
commit policy in 2.4 applies. Their sha256 and the exact training command are committed,
so anyone with the pinned zip can retrain and compare digests. Bit-exact retraining is
expected on the same CPU and JAX version. Any divergence across machines is recorded, not
hidden.

## 7. Phases

| Phase | Content | Stop rule |
|---|---|---|
| **0** | this spec | none |
| **1** | builder: zip reader (digest-checked), grammar, labels, grouping, split; feasibility scripts with tests (they must reproduce section 3 exactly); A0; the 200-label audit (4.4) | 4.4 gate fails twice |
| **2** | arm A training (dev selection), LLM arms on dev, majority, freeze, single test run | none before test; 6.4 is reported whatever it shows |
| **3** | `symptom_mention` and `outcome` (exploratory) | waits for the MedDRA check (2.3) |
| **4** | transfer diagnostic: arm A run on ADJ106's **dev** narratives (through ADJ106's dev-only loader). Asks whether VAERS-trained temporal spans help Naranjo item 2 ("did the event appear after the drug was given?"). Diagnostic only; it changes no ADJ106 result and never reads ADJ106 test. | none |
| **5** | Brighton rulebook stage (section 8) | waits for enough years |

## 8. Later: a Brighton rulebook stage

This is not in scope until enough years are on hand. Brighton Collaboration case
definitions are rulebooks in the ADJ48/Naranjo sense: levels of diagnostic certainty from
the presence of findings. With an extractor that cites findings, a deterministic
Brighton evaluator could grade a report's certainty level, or abstain.

The reference answer would need its own pre-registration, because VAERS does not code
Brighton levels. A coded MedDRA term is not a Brighton level. That stage gets its own
section before any code.

## 9. Layout (planned)

```
README.md                  this spec
CHANGELOG.md
data/MANIFEST.json         digests and sizes of owner-supplied zips (no data)
builder/                   phase 1: zip reader, grammar, labels, grouping, split, A0;
                           feasibility/ (section 3 scripts + tests); audit/ (counts only)
extractor/                 phase 2: arm A (ADJ106 v2 architecture, new predicates), resolver, gate
arms/                      phase 2: LLM arms, majority, evaluator, phase_freeze.json
required_capabilities.json
```

Outputs (labels, splits, predictions, weights) go to a local directory outside the
repository and are never committed (2.4).

## 10. Owner rules, restated for this experiment

* **No Claude-written training text.** Every training sentence is a real VAERS narrative.
  Claude writes code, prompts for the local LLM arms (instructions, not training data),
  and audit verdicts.
* **No evasion of site controls.** VAERS data enter only as zips the owner downloaded.
* **No reverse engineering of any model.** The comparison arms are permissive
  open-weights models run locally as published.
* **Abstention over hallucination.** The primary metric counts a wrong answer against an
  arm and treats an abstention as neutral (6.4.2).
