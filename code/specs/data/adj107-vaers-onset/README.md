# ADJ107: VAERS onset evidence, with real-narrative spans checked against structured fields

Status: **phase 2 done: arms frozen (16.6), the single test run reported (17, 17.1).**

* Arm A: 13.
* LLM arms: 13.3.
* A+ meets the owner's bar on dev phrase-answerable rows: 16.5.
* E1, the reader on a held-out year (2018), pre-registered: section 19.

Phase 1 (builder, labels, audit gate) is done:
sections 4.5-4.7, 5.4 and 11. No test-split outcome has been computed by any arm. The
phase-1 status, kept as written: the section-3 numbers are re-derived exactly by the
committed scripts; the precision gate failed on round 1, passed on round 2 after the one
allowed filter revision, and the later grammar revision passed its own audit.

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
| 2018 | `2018VAERSData.zip` | 11,420,876 bytes (19.1) | `690e7c908ece09bd464637f7cec691002dcf8510701a1852802a1652454dd98b` |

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

## 3. Feasibility (2019; re-derived exactly in phase 1)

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

### 3.6 Re-derivation (phase 1)

`feasibility/feasibility.py` and `feasibility/interval_agreement.py` are committed
byte-identical to the digests in 3.1. Run on the unpacked 2019 CSVs, their outputs
(`results/2019/feasibility.json`, `results/2019/interval_agreement.txt`) are
byte-identical to the scratch outputs that gave section 3.2. These two scripts read the
unpacked CSV directory, not the zip. The builder (`builder/build.py`) is the one that
checks the zip against the manifest.

### 3.7 A report can have several rows (found in phase 1)

Section 3 says "reports"; the scripts counted **rows**. The 2019 data CSV has 50,742 rows
but 49,786 distinct `VAERS_ID`s: 896 IDs appear on 2 to 9 rows that differ in the
`ORDER` column and in other fields, the narrative and the coded dates included. These
are versions of one report. Phase 1 makes the row the unit, keyed `VAERS_ID#ORDER`, and
puts every row of one `VAERS_ID` into the same group (5.1), so versions never straddle a
split.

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

### 4.5 Phase-1 result: the precision gate (filter v1 failed, v2 passed)

The audit sampler (`builder/audit.py`, seed `adj107-audit-v1`) was committed before any
sample was drawn (commit ba29453). Verdict counts are in `results/2019/audit_round*.json`.

| Round | Rules | Pool | Clean / partial / wrong | Wilson 95% on clean | Gate (lower ≥ 0.85) |
|---|---|---|---|---|---|
| 1 | filter v1 | 200 train labels (of 5,248) | 175 / 9 / 16 | 0.822 to 0.914 | **fail** |
| 2 | filter v2 | a fresh 200 train labels (round 1 excluded; of 4,606) | 186 / 10 / 4 | 0.886 to 0.958 | **pass** |

**Round 1 failure categories (wrong).** They group as follows:

* 6: a same-day co-administration or another event ("also received", "was vaccinated
  with", "left the room");
* 5: duration, persistence or recovery ("lasted", "persisting", "went away", "better",
  "for 15 minutes after");
* 2: an interval timed from another event;
* 2: a decimal read as an integer ("3.5 hours" as "5 hours");
* 1: advice.

**Filter v2** (`builder/onset.py`, section 2 of the file) adds one rule per wrong category.
The list of rules and the category each answers is in the module. The one revision
README 4.4 allows was used here.

**Round 2 residual errors.** The 4 wrong labels were:

* 2: "later" timed from another event;
* 1: a recovery where an onset verb was nearer;
* 1: a drug start read as an onset.

The 10 partial labels were mostly observation times ("called the pharmacy 3 days
post"), a recurrence, or a progression.

### 4.6 The A0 error diagnostic, grammar G2 and the oracle

Arm A0 answered wrongly on 18-28% of its dev answers (6.1). To see why, Claude read 50
seeded train rows where A0's interval excluded `NUMDAYS`
(`results/2019/a0_wrong_diagnostic.json`):

| Category | Count | Meaning |
|---|---|---|
| grammar mis-reading | 21 | "less than a day after" read as exactly 1 day; "2 to 3 days" read as 3; "within 24 hrs" not allowed to cross midnight |
| text vs coded dates | 12 | the narrative is read correctly but states a different onset than `NUMDAYS` |
| reader error | 17 | the phrase times a visit, a call, a progression or a persisting symptom |

The 21 grammar mis-readings affect the labels as well as A0. So the grammar was revised
to **G2**: every phrase states an interval of days `[lo, hi]`, and "less than/under",
ranges and midnight crossing are parsed (table in `builder/onset.py`, section 1).

This is a revision of step 2 of 4.2, which 4.4 did not provide for. It is reported as a
divergence (section 11) and was checked by its own audit:

| Round | Rules | Pool | Clean / partial / wrong | Wilson 95% | Gate |
|---|---|---|---|---|---|
| 3 | filter v2 + G2 | 100 train labels that G2 added (814 overall) or whose span it changed (234 overall) | 96 / 1 / 3 | 0.902 to 0.984 | pass |

G2 also removed 124 labels (mostly reports where a second phrase now agrees). Weighting
round 2 (unchanged labels) and round 3 (added or changed labels) by their share of the
final 5,296 labels, the estimated clean rate of the label set is **0.94**.

**The oracle is imperfect.** In the diagnostic, 12 of 50 A0 "wrongs" (24%, Wilson 95%
14% to 37%) were narratives that state a different onset than the coded dates: a
correct reading scored as wrong. So the P-all right/wrong metric (5.2) is a *lower bound*
on correctness for every arm. Section 6.7 (pre-registered before any arm-A or LLM run)
adds an adjudication of each arm's wrongs, so the noise is measured rather than assumed.

### 4.7 Label counts (2019, filter v2 + G2)

| | train | dev | test | total |
|---|---|---|---|---|
| rows | 40,429 | 5,209 | 5,104 | 50,742 |
| P-all (valid `NUMDAYS`) | 30,928 | 3,933 | 3,927 | 38,788 |
| `onset_interval` labels | 4,235 | 506 | 555 | 5,296 |

Rows without a label, by reason:

| Reason | Rows |
|---|---|
| no valid `NUMDAYS` | 11,954 |
| no phrase | 27,038 |
| no phrase agrees | 2,918 |
| several agree | 1,635 |
| context filter | 1,901 |

Families of the 5,296 labels:

| days | relative day | sub-day | weeks | within |
|---|---|---|---|---|
| 2,243 | 893 | 1,514 | 266 | 380 |

Date labels (secondary): 3,208 `vax_date` and 1,990 `onset_date`.

Arm A0 on **dev** P-all (the rule, frozen at filter v2 + G2), against `NUMDAYS`:

* 545 right, 121 wrong, 3,267 abstain;
* coverage 16.9%;
* wrong rate on answered 18.2% (Wilson 95% 15.4% to 21.3%).

On the dev labels A0 is right on 477 of 506 and abstains on 29.

A0 is a baseline, not a candidate. Its error rate is the bar the learned extractor is
compared against (6.4.5).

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

### 5.4 Phase-1 grouping result (2019)

49,786 `VAERS_ID`s on 50,742 rows form **47,303 groups**. 45,740 groups are a single
`VAERS_ID`; the largest has 80 members. The full size histogram is in
`results/2019/build_summary.json`. Manufacturer templates did not collapse into one
giant group, because the free-text slots (dates, symptoms) keep most of them below 0.8
estimated Jaccard.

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

### 6.2b The P-all metric is scored against an imperfect oracle (added in phase 1, before any arm ran)

See 4.6. Every arm's P-all "wrong" count includes readings that are correct but disagree
with `NUMDAYS`. 6.7 measures this per arm.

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

### 6.7 Adjudicated wrongs (pre-registered in phase 1, before any arm-A or LLM run)

For each arm, on **dev**, Claude reads a seeded sample of up to 50 of the arm's P-all
wrong answers and sorts each into the 4.6 categories:

* **reader error**: the cited span is not the onset statement;
* **grammar**: the span is right but the stated interval was mis-parsed;
* **oracle disagreement**: the span is the onset statement and states an interval the
  coded dates contradict;
* **uncitable**: LLM arms only, where the quote fails the byte check.

The adjudicated wrong rate on answered, (wrong − oracle disagreement) / answered, is
reported next to the raw one, with the sample-based correction and its interval. The
success criteria in 6.4 stay on the **raw** rate, as pre-registered. The adjudicated rate
is reported, never substituted.

On test, the same adjudication runs once, after the single test run, on the same terms.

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
builder/                   phase 1 (built): onset.py (grammar, filter, labels, A0, dates),
                           groups.py (MinHash grouping, split), build.py (zip -> local
                           records + committed counts), audit.py (sampler, tally), tests
feasibility/               the section-3 scripts, byte-identical to their pinned digests
results/2019/              committed counts only: feasibility, build summary, audits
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

## 11. Divergences from this spec (phase 1)

* **The unit is the row, not the report (3.7).** 896 `VAERS_ID`s have several versions.
  Rows of one ID share a group and so a split.
* **Context filter v2 (4.5)** is the one revision 4.4 allows, made after round 1 failed.
  It also adds onset-verb forms seen in clean round-1 labels (appeared, broke out,
  became, occurred, felt, complained) and the anchor word "administration".
* **Grammar G2 (4.6)** is a second revision, of step 2, which 4.4 did not provide for. It
  was made because the A0 diagnostic showed the grammar, not the filter, mis-read 21 of
  50 sampled errors. It changed 1,048 labels (added or widened), and those got their own
  100-label audit (round 3, passed). The filter-v2 / pre-G2 label set is reproducible
  from commit c70494c if G2 is ever questioned.
* **Intervals are `[lo, hi]`, not `(days, tolerance)`.** Same information, but a bound
  ("less than a week") is not symmetric.
* **Test outcomes in the builder.** In two phase-1 builder runs (filter v2 before G2, and
  G2), `build.py` also printed arm A0's right/wrong/abstain counts on the *test* split.
  No decision used them: filter v2 came from the round-1 train audit and G2 from the
  train-only A0 diagnostic. The builder no longer computes any outcome on test, and a
  test asserts that. A0's test result is reported only from the single frozen run
  (6.5).
* **Audits are by Claude.** The spec allowed this (4.4). Every verdict is a judgement on
  a real label, never a written sentence. Verdicts are committed as counts with
  categories, not as text.

## 12. Phase 2: arm A, the LLM arms and dev selection (pre-registered before any training or LLM run)

Everything in this section was committed before the first training step or the first LLM
call. What happens is reported in section 13, whatever it shows.

### 12.1 Arm A: training

* **Model.** `extractor/adj107_core.py` uses ADJ106's extractor-v2 encoder with the same
  shapes: D 128, 3 layers, 4 heads, FF 512, a width-5 convolution, and byte windows of
  W = 320. It has one head over the labels O / B-onset / I-onset.
* **Training rows (train split only).** The trainer drops every dev and test row before
  building a window. Three pools are used:
  * **pos:** rows with an `onset_interval` label: B/I on the span, O on every other byte;
  * **neg:** rows with a valid `NUMDAYS` whose phrases all disagree with it (`none_agree`):
    every byte O;
  * **bg:** rows with a valid `NUMDAYS` and no phrase at all: every byte O.

  Rows of unknown status are not used: several agreeing phrases, a filter-rejected
  agreeing phrase, or no valid `NUMDAYS`. The neg pool is noisy by 4.6, because some of
  its phrases are true onset statements that the coded dates contradict. That noise is
  accepted and not cleaned.
* **Batch.** 32 windows per step:
  * 16 windows that hold a pos label;
  * 10 neg windows that hold a grammar phrase;
  * 6 drawn from all windows in proportion to pool size.
* **Optimisation.**
  * Loss: cross entropy with span bytes weighted 3, as ADJ106.
  * AdamW: learning rate 2e-3, 150 warmup steps, cosine decay to 5%, weight decay 0.01,
    gradient clip 1.0.
  * **3,000 steps, seed 0**, with checkpoints at 1,000, 2,000 and 3,000.
  * Single-threaded XLA on CPU, float32.
* **What is recorded.** `results/2019/train_meta.json` records the code digest (the core
  plus the grammar), a digest of every batch, each checkpoint's weight digest, the
  window counts and the timing. Weights stay outside the repository (6.6).

### 12.2 Arm A: decoding and the resolver

* **Decoding.** Each window is run alone. The BIO path is decoded by Viterbi. A span's
  score is the mean of P(B) + P(I) over its bytes. Whitespace is trimmed and spans are
  snapped to UTF-8 boundaries.
* **Resolver** (`resolve`), at a threshold τ:
  * spans scoring below τ are dropped;
  * a kept span is *parseable* if the G2 grammar finds exactly one phrase in its bytes,
    and that phrase's interval is the span's interval;
  * no kept span gives `no_span`; kept spans that are all unparseable give `unparseable`;
  * otherwise the answer is the intersection of the parseable intervals. An empty
    intersection gives `conflict`, an abstention, as in ADJ106's gate.
* **Citations.** Every answer cites the spans it used. Each quote equals the input bytes
  by construction and is re-checked by the evaluator.

So arm A cannot state an interval the grammar cannot read. What it learns is *which*
phrase is the onset statement. That is the same job A0's hand-written filter does,
which is what makes 6.4.5 a clean comparison.

### 12.3 Arm A: selection on dev (one rule, fixed now)

* **Grid:** checkpoints {1000, 2000, 3000} × τ ∈ {0.5, 0.6, 0.7, 0.8, 0.9, 0.95}.
* **Eligibility:** a configuration must answer at least 50% of the dev P-label rows
  (criterion 3).
* **Choice:** among eligible configurations, the one with the lowest dev P-all raw wrong
  rate on answered. Ties go to higher dev P-all coverage, then the earlier checkpoint,
  then the lower τ.
* **No eligible configuration:** choose the one with the highest P-label coverage, and
  report that criterion 3 failed on dev.

### 12.4 LLM arms (B1 Qwen3-8B, B2 Phi-4-mini)

* **Models and runtime.** These are the same pinned GGUF files and llama.cpp runtime as
  ADJ105/ADJ106: digests are checked on load, CPU, 3 threads, seed 107.
* **Prompt.** `arms/prompts/` is written by Claude as instructions and frozen by sha256.
  It asks for the whole calendar days from vaccination to the onset of the first
  reported adverse event, as JSON with a verbatim quote, or `unknown` if the narrative
  does not say.
  * The model sees only the narrative, truncated to 2,000 bytes. It sees no structured
    field.
  * Control tokens are tokenised separately from narrative text, so a narrative cannot
    inject one (ADJ106's segment rule).
* **Decoding.** Greedy, temperature 0, constrained by a JSON-schema grammar: `answer`
  ∈ {known, unknown}, then `quote` (at most 300 characters), then `days` (0 to 3650).
  At most 160 tokens. Qwen3 runs in its documented non-thinking mode.
* **Scoring** (`arms/score.py`, deterministic, from the recorded raw output):
  * `unknown`, or output that does not parse, is an abstention.
  * Otherwise the answer is [days, days]. If the quote is verbatim (strict byte check)
    and the G2 grammar reads exactly one phrase in it whose interval contains `days`,
    the answer is that interval. The LLM gets the same benefit of the grammar as arm A.
  * An answer whose quote fails the byte check still counts as answered for the raw
    metric. It is reported as **uncited**.
* **Sample.** The 400-row dev subsample from 6.2a.
* **Pilot.** 20 dev rows drawn from outside the 400 with `random.Random("adj107-llm-v1|pilot")`.
  The pilot is used only for timing and for checking that outputs parse. Its answers are
  not scored.

### 12.5 Dev report

The following are reported on the full dev split and on the shared 400:

* arms A (selected), A0, M, B1 and B2;
* right / wrong / abstain, coverage and wrong rate on answered with Wilson intervals;
* citation validity and the per-stratum breakdown (6.2);
* the 6.7 adjudication of each arm's wrongs (up to 50 per arm).

Then the freeze is committed (6.5) and the single test run follows.

### 12.6 Expectations (stated before running)

* **Arm A against A0:** lower raw wrong rate on dev than A0's 18.2%, at A0's coverage or
  higher. A learned context model should beat the hand filter on the reader-error
  category.
* **Criterion 2 (raw wrong rate ≤ 2%):** probably **not** met by any arm, because about a
  quarter of A0's wrongs were oracle disagreements (4.6). The adjudicated rate (6.7) is
  the more informative number. This is stated now so it cannot be read as an excuse
  afterwards.
* **LLM arms:** they answer more often than A and A0, because they can also compute from
  dates written in the text. Their raw wrong rates will be higher. Qwen3-8B will do
  better than Phi-4-mini.

## 13. Phase 2 results on dev (no test outcome has been computed)

Everything below is on the **dev** split. The numbers come from committed counts:
`results/2019/train_meta.json`, `dev_armA.json`, `adjudication/dev_*.json`.

### 13.1 Arm A: training

* 3,000 steps in 4,198 s on one CPU core, seed 0. Final batch loss 0.0081.
  668,419 parameters.
* Windows: pos 14,268 (4,235 hold a label), neg 7,719 (2,680 hold a phrase), bg 45,729.
  No label was lost to a window cut.
* The code digest (core plus grammar) was identical at the start and the end of the run.
  Checkpoint weight digests and batch digests are recorded.

### 13.2 Arm A: selection (12.3) and the dev result

The grid of 3 checkpoints x 6 thresholds is in `dev_armA.json`. Every setting with
P-label coverage of at least 50% was eligible (16 of 18). The rule selected
**checkpoint 2,000 at tau 0.9**.

Full dev P-all, 3,933 rows. Every arm sees the same 2,000-byte cut.

| Arm | Right | Wrong | Abstain | Coverage | Wrong rate on answered (Wilson 95%) | Citation validity |
|---|---:|---:|---:|---:|---|---:|
| **A** (step 2,000, tau 0.9) | 423 | 16 | 3,494 | 11.2% | **3.6%** (2.3-5.8%) | 1.0 |
| A0 (rule) | 545 | 122 | 3,266 | 17.0% | 18.3% (15.5-21.4%) | 1.0 |
| M (always 0 days) | 2,180 | 1,753 | 0 | 100% | 44.6% (43.0-46.1%) | - |

* **P-label coverage** of A: 57.8% (criterion 3 asks for 50% or more).
* **Spans** on P-label: exact precision 0.980, recall 0.570, F1 0.721. Overlap F1 is 0.728.
* **Why A abstained**:
  * no span above tau: 3,418 rows;
  * a span the grammar cannot read: 73;
  * two cited spans that conflict: 3.
* **Replay.** Re-running the resolver on the recorded spans reproduces the decision
  digest (`8d29c3b0...`).

**What the grid shows, beyond the selected point.** The rule optimises the wrong rate,
so it picked a conservative threshold. The other grid points show the trade-off; they
are reported, not selected:

* At checkpoint 2,000 and tau 0.5, A reaches A0's coverage (17.0%) with a wrong rate of
  9.3% (Wilson 7.3-11.7%). That is half of A0's 18.3%.
* At tau 0.95, A answers 9.1% at a wrong rate of 2.8%.

**Against the 12.6 expectations:**

* "Lower raw wrong rate than A0": **met**, 3.6% against 18.3%, and the intervals do not
  overlap.
* "At A0's coverage or higher": **not met at the selected point** (11.2% against
  17.0%). It is met at tau 0.5, at twice A0's precision, but 12.3 fixed the rule and the
  rule chose 0.9.
* So criterion 6.4.5 ("A's coverage on P-all exceeds A0's") is expected to **fail** on
  test. 6.4.2 (raw wrong rate of 2% or less) is expected to fail too, as stated in 12.6.

### 13.2a The 6.7 adjudication

Claude read the wrongs: all 16 of arm A's, and the seeded 50 of A0's 122.

| Arm | Read | Oracle disagreement | Reader error | Grammar | Adjudicated wrong rate |
|---|---:|---:|---:|---:|---|
| A | 16 of 16 | 14 | 2 | 0 | **0.46%** (2 of 439 answered) |
| A0 | 50 of 122 | 21 | 25 | 4 | 10.6% (8.1-12.9% over the Wilson range of the oracle share) |

* Fourteen of A's sixteen "wrongs" cite a sentence that plainly states the onset, and the
  coded dates contradict it. Its two real misreadings both cite a sentence about the
  visit, not the onset ("presented two days after"; a treatment "on the same day").
* A0's remaining errors are mostly readings of the wrong sentence: duration,
  persistence, a follow-up visit, another person, a dosing schedule. This is the
  category a learned context model was expected to remove (12.6), and on dev it did.
* All of A's wrongs were read, so its adjudicated rate is an exact count on dev, not a
  sample estimate. The tool's Wilson range (0.13-1.31%) is the sample formula and is
  conservative here. The raw rate remains the pre-registered metric.

### 13.3 LLM arms (B1 Qwen3-8B, B2 Phi-4-mini)

* **Freeze.** The prompt bundle `06f39891...` (`arms/prompts/FROZEN.json`) was committed
  before the first model call. Every recorded completion carries it.
* **Pilot** (20 dev rows outside the 400). Both models produced output that parsed on
  20 of 20 rows.
  * Qwen3-8B: 18.3 s per report, answered 13 of 20.
  * Phi-4-mini: 6.8 s per report, answered 3 of 20.
  * Both are under the 60 s cut-off in 6.2a, so neither sample was reduced.
* **Dev 400** (`results/2019/dev_llm.json`, `adjudication/dev_{qwen,phi}.json`). Every
  completion parsed, none hit the token cap, and all carry the frozen bundle.

| Model | Right / wrong / abstain | Coverage | Raw wrong rate (Wilson) | Quote verbatim | Wall time per report (mean) |
|---|---|---:|---|---:|---:|
| Qwen3-8B | 140 / 84 / 176 | 56.0% | 37.5% (31.4-44.0%) | 90.6% | 17.4 s |
| Phi-4-mini | 26 / 20 / 354 | 11.5% | 43.5% (30.2-57.8%) | 91.3% | 6.4 s |

  * **Adjudication (6.7).** Claude read the seeded 50 of Qwen's 84 wrongs and all 20 of
    Phi's.

| Model | Read | Oracle | Reader | Grammar (interval misread) | Uncitable | Adjudicated wrong rate |
|---|---|---:|---:|---:|---:|---|
| Qwen3-8B | 50 of 84 | 7 | 32 | 6 | 5 | 32.3% (27.7-34.9%) |
| Phi-4-mini | 20 of 20 | 3 | 7 | 7 | 3 | 37.0% |

  * For an LLM arm, "grammar" means the cited span holds the onset statement but the model
    returned another number from it: almost always the duration ("lasted 2 days") in place
    of the onset ("within 1 hour").
  * Most reader errors cite a duration or persistence sentence ("It has been 7 days and
    arm still hurts", "continues after 6 mos"), a visit, or the vaccination itself. Or
    they give a day count when the text names no vaccination date.
  * 43 of Qwen's answers were widened by the grammar benefit (6.2a); Phi's, 3.
* **The owner's bar on the same 400 rows** (15.1; 59 rows are answerable, 53 of them
  phrase-answerable):

| Arm | Answerable: abstain | Answerable: wrong (of answered) |
|---|---:|---:|
| Qwen3-8B | 1.7% (1 of 59) | 12.1% (7 of 58) |
| Phi-4-mini | 61.0% (36 of 59) | 21.7% (5 of 23) |
| A+ round 1 (16.1) | 8.5% (5 of 59) | 1.9% (1 of 54) |
| A0 | 13.6% (8 of 59) | 0% (0 of 51) |

  Qwen almost never abstains when the data is there, but one answer in eight is then wrong.
  Phi abstains on most rows. Neither meets the bar.

### 13.4 Phase-2 divergences and clarifications

* **The 400-row sample takes one row per group.** 6.2a says "over the sorted group keys".
  The draw samples 400 group keys and takes each group's P-all row with the smallest row
  id, so near-duplicate narratives (5.4) cannot take two places. The pilot draws 20 more
  groups outside those 400.
* **The `days` bounds are enforced by the parser, not the grammar.** This version of
  llama.cpp's schema converter emits an unbounded integer rule. `score.parse_llm` rejects
  anything outside 0-3650 as unparseable, which counts as an abstention.
* **A0 rescored on the 2,000-byte cut.**
  * Phase 1 scored A0 on the full narrative: 545 / 121 / 3,267.
  * On the shared cut it is 545 / 122 / 3,266. 119 dev P-all rows are longer than
    2,000 bytes.
  * Phase-2 comparisons use the cut, as 6.2a requires.
* **A grammar hardening applied after training.** Security review round 2 found that
  `_num` used `int()` on any digit run. Runs longer than nine digits are now read as
  10^9.
  * The change was made after training ended, so training's code digest (`767e529b...`)
    covers the old `_num`. Dev tagging and selection ran with the new one (`65d2a6fd...`).
  * A full rebuild from the pinned zip with the new grammar is byte-identical to the
    phase-1 build, so labels, pools and A0 are unchanged.
* **The resolver has two copies.** `evaluate.py` holds a copy so that selection runs
  without JAX. A test checks that both copies give identical output.
* **Private outputs.** Every per-report file is opened with `paths.open_private`: outside
  any git tree, `O_NOFOLLOW`, mode 0600. CSV fields are capped at 64 KiB; the largest
  field in the pinned data is 26,639 characters.


## 14. Arm A v2: masked negatives (pre-registered before v2 training)

Written after the dev results in 13.2-13.2a and committed before the first v2 training
step. The owner asked for the errors to be fixed and the model retrained.

### 14.1 The change, and why

13.2a found that 14 of arm A's 16 dev wrongs cite a sentence that plainly states the onset,
contradicted by the coded dates. The **neg** training pool (12.1) is made of exactly such
rows: phrases are present and none agrees with `NUMDAYS`.

* In the 2,387 train neg rows, 1,069 rows hold 1,231 phrases that pass the context filter.
  By 4.6 and 13.2a, many of these are real onset statements.
* v1 labels their bytes O. So v1 is trained to *suppress* onset statements that look
  exactly like its positives. That pushes scores down and coverage with them (11.2%
  against A0's 17.0%).

**v2 changes one thing:** in neg rows, the bytes of phrases that pass the context filter
are ignored in the loss (label -1, as straddling spans already are).

* Every other neg byte stays O. That includes phrases the filter rejects (durations,
  visits, other people), so the hard negatives that removed A0's reader errors are kept.
* Pools, batch mix, optimiser, 3,000 steps, seed 0, checkpoints, resolver, the 12.3 grid
  and the selection rule are all unchanged.
* `train.py --neg-mask`; weights are prefixed `adj107v2`.

### 14.2 Which arm A goes to test (fixed now)

v2 is selected on dev by the 12.3 rule. **v2 replaces v1 as arm A** for the single test
run only if both hold at its selected setting:

1. its dev P-all coverage is higher than v1's (11.2%);
2. its dev raw wrong rate is at most v1's upper Wilson bound (5.8%).

Otherwise v1 stays as arm A. Both are reported either way.

Dev has now been used twice: once to select within v1, and once to choose between v1 and
v2. So the chosen arm's dev numbers are optimistic. The test split is untouched and
decides.

### 14.3 Expectations (stated before training)

* Coverage rises towards A0's 17%, because onset statements are no longer pushed down.
* The raw wrong rate rises somewhat. The extra answers include more oracle disagreements,
  which count as wrong against `NUMDAYS`. The adjudicated rate should stay low.
* If coverage does not rise, the neg-pool explanation is wrong, and we say so.

## 15. The owner's bar: no abstention when the narrative gives the full data (pre-registered)

The owner's instruction, verbatim: "Abstaining is fine. But when you have situations where
the full data is provided, it still can't abstain. That is the bar that I would hold it
to."

This section was written after the 13.2 dev results and one diagnostic of arm A's
abstentions (below). It was committed before any number was computed with the methods it
introduces.

### 15.1 The answerable set and the bar

A P-all row is **answerable** when its narrative, as shown (2,000 bytes), carries the full
data for the onset interval. There are two kinds:

* **phrase-answerable:** the row has an `onset_interval` label (4.2), with the span inside
  the shown text. The narrative states an interval, that interval agrees with the coded
  dates, and it passes the context filter;
* **date-answerable:** the narrative states both the vaccination date and the onset date.
  These are the 4.3 date labels, unambiguous mentions of `VAX_DATE` and `ONSET_DATE`, so
  their difference is `NUMDAYS`.

On dev, 505 rows are phrase-answerable and 91 are date-answerable; 42 of the
date-answerable rows have no phrase label.

**The bar, per arm, on the answerable rows:**

* **abstention ≤ 2%**: it essentially never abstains;
* **raw wrong rate on answered ≤ 2%.**

Both are reported with Wilson intervals, separately for phrase-answerable and
date-answerable rows. Away from the answerable set, abstaining is fine; the P-all wrong
rate there is still reported.

The bar becomes **success criterion 6.4.6**, evaluated on test with the others. Criteria
6.4.1-6.4.5 are unchanged.

### 15.2 The diagnostic that motivates the fix

On the 505 phrase-answerable dev rows, the selected v1 arm abstains on 114 (13.2):

* 60 have no decoded span;
* 50 have a span that overlaps the stated phrase but with wrong boundaries, so the
  grammar cannot read it;
* 4 have two conflicting spans;
* relative-day phrases ("the next day") are the weakest family: 43 of 94 abstained.

Lowering tau below 0.5 changes nothing, because Viterbi decoding emits only spans the
model already prefers. A0 answers 94.3% of these rows with no wrong answer.

### 15.3 Fix 1: grammar-proposed, model-scored candidates (arm A-cand)

This is a decoding change. The trained weights are unchanged, and it applies to v1 and v2
alike.

* **Candidates.** Every G2 phrase in the shown narrative, whether or not it passes the
  context filter, with its exact byte span and interval. Boundaries come from the
  grammar, so every candidate is readable by construction.
* **Score.** The mean, over the candidate's bytes, of the tagger's P(B) + P(I).
  Windows do not overlap, so each byte has one probability.
* **Decision at threshold tau.** Answer the highest-scoring candidate's interval if its
  score is at least tau, citing its span; otherwise abstain (`low_score`, or
  `no_candidate` if the grammar finds none). Ties go to the earlier span.
* **Grid.** Checkpoints {1,000, 2,000, 3,000} x tau {0.05, 0.1, 0.2, 0.3, 0.4, 0.5,
  0.7, 0.9}.

### 15.4 Fix 2: a date reader (arm D), developed on train only

A deterministic reader of the narrative's own dates. It uses no structured field at
inference.

* **Rule.** Find the full calendar dates in the text: numeric, ISO and month-name forms,
  with a year. Ambiguous numeric day/month forms are excluded, as in 4.3.
  * A **vaccination date** is a date in a sentence with a vaccination cue.
  * An **onset date** is a date in a sentence with an onset cue and no vaccination cue.
  * If exactly one distinct vaccination date and one distinct onset date are found, and
    onset ≥ vaccination, answer [onset − vaccination, same], citing both spans.
    Otherwise abstain.
* **Development.** The rule is developed and tuned on **train** rows only, against the
  train date labels. Its precision and recall on train are reported. The frozen rule is
  then run on dev once.

**15.4a D as frozen (train only).** The rule went through four revisions on train rows.
Each was driven by train failures:

1. vaccination words inside "after receiving ..." are blanked;
2. lot expiry and report-receipt dates are dropped;
3. bare symptom words count only when the sentence has no visit cue, and drug starts get
   their own role;
4. each date owns the stretch between its neighbouring dates, a cue to its left wins,
   and the latest vaccination before the first onset date is used.

Frozen result on **train**:

| Rows | Right | Wrong | Abstain | Coverage | Wrong on answered |
|---|---:|---:|---:|---:|---:|
| Date-answerable (883) | 747 | 22 | 114 | 87.1% | 2.9% |
| All P-all | 2,196 | 380 | 28,352 | 8.3% | 14.8% |

Many of the P-all wrongs read dates the coded fields contradict ("12 days after receiving",
coded 10), which is the 4.6 oracle problem again. D's remaining failures are reports
where:

* the first symptom is stated without a date ("soon after", "the night after") and only a
  later event is dated;
* the only dated "onset" is a visit.

The first kind is left to A-cand, which answers before D in A+. Dev has not been read with
D.

### 15.5 The combined arm A+ and its selection (replaces 12.3 for the final arm A)

**A+ = A-cand, falling back to D.**

* If A-cand answers, its answer stands.
* Otherwise, if D answers, D's answer stands.
* If both answer with disagreeing intervals, A-cand stands and the disagreement is
  counted.

**Selection on dev, over checkpoints x tau, for v1 and v2 weights alike:**

1. The arm must meet the 15.1 bar on dev phrase-answerable rows: abstention ≤ 2%.
   Among the settings that meet it, choose the lowest dev P-all raw wrong rate.
2. If no setting meets it, choose the lowest phrase-answerable abstention, and the bar is
   reported as failed on dev.
3. Ties go to the lower P-all wrong rate, then v1 over v2, then the earlier checkpoint,
   then the lower tau.

This replaces the 14.2 rule for choosing between v1 and v2. 14.2 was written before the
owner's bar and optimised the P-all wrong rate. The original 12.3 arm A (v1, step 2,000,
tau 0.9) is still reported, as is v2 by the 14.2 rule.

### 15.6 Expectations (stated before computing)

* A-cand removes the 50 boundary failures by construction, and reaches phrase-answerable
  abstention close to A0's 5.7% or below. Whether it gets under 2% depends on the 29 rows
  where A0 sees two context-passing phrases; there the model has to pick one.
* The P-all wrong rate at low tau rises towards A0's, because a low threshold answers on
  more non-onset phrases. The P-all wrong rate is the price of the bar, and it is
  reported.
* D answers a majority of the 42 date-only rows at a low wrong rate. Date roles are
  sometimes unclear ("seen on 3/5 for symptoms that began ..."), so not all of them.


## 16. Round 1 of the owner's bar, and round 2 (pre-registered before round 2 touched dev)

### 16.1 Round 1: v2 training and the 15.5 selection

* **v2 training** (14.1; `results/2019/train_meta_v2.json`).
  * 3,000 steps in 4,721 s on one core; final batch loss 0.0045.
  * 1,231 neg-row phrases were masked, as counted in 14.1.
  * The code digest (`b7081290...`) matched at the start and the end. Checkpoint digests
    match the candidate files.
* **Selection (15.5).** 48 settings: v1 and v2 x 3 checkpoints x 8 thresholds
  (`results/2019/dev_aplus_r1.json`). The rule chose **v2, step 2,000, tau 0.1**.
  Replay of the decisions was byte-identical.

Full dev: 505 phrase-answerable rows and 91 date-answerable rows (548 answerable in all).

| Arm | Phrase-ans: abstain / wrong | Date-ans: abstain / wrong | P-all coverage / wrong |
|---|---|---|---|
| A+ (v2:2000, tau 0.1) | **1.98%** / 2.02% | 15.4% / 7.8% | 28.0% / 21.9% |
| A-cand alone | 1.98% / 2.02% | 26.4% / 3.0% | 25.9% / 21.1% |
| D alone (frozen 15.4a) | 73.9% / 6.8% | 16.5% / 5.3% | 7.1% / 15.3% |
| A0 | 5.7% / 0% | 46.2% / 0% | 17.0% / 18.3% |
| A (12.3, v1) | 42.2% / 0.7% | 33.0% / 0% | 11.2% / 3.6% |

* **Phrase-answerable rows: the abstention half of the bar is met** (10 of 505). The
  wrong half misses by one row: 10 of 495 is 2.02%. At v1:2000 tau 0.05 both halves were
  met (1.58% / 1.81%). 15.5 selects on abstention alone, so it took the setting with the
  lower P-all wrong rate.
* **Date-answerable rows fail the bar:** 15.4% abstain and 7.8% wrong. Citation validity
  is 100% for every answer. The cost is the P-all wrong rate: 21.9% against arm A's 3.6%,
  as 15.6 expected.
* **v1 against v2 under the 14.2 rule:** reported with round 2 (16.4), from the same
  checkpoints.

### 16.2 What round 1 showed (Claude read dev rows; this is a dev look)

Claude read all 20 date-answerable rows that A+ got wrong or abstained on. This is a
second use of dev, and it informs round 2. So **round-2 dev numbers are optimistic. Test
decides.**

* **D's cue gaps (code faults).**
  * "was given the Quadracel": `DRUG_RE` also matches "given", the two cues tie, and the
    date gets no role.
  * "injection of Shingrix" and "vaccine was delivered" are not vaccination cues.
  * "Mother reported redness ... on 5/23" loses its symptom words, because any
    "reported" in the sentence switched them off.
  * "Involuntary movement" and "dark spots" are not symptom words.
* **Clashes.** Two dev wrongs are rows where A-cand and D disagree and D was right
  ("196 days after receiving SHINGRIX and 99 days after ..."; "the following day" in a
  later paragraph). Under 15.5, A-cand always wins a clash.
* **Label convention.** Of the date-answerable abstentions, several have a coded onset
  that is a clinic visit, a positive pregnancy test or a second dose. The text does not
  call these the onset ("visited her physician on 09/25"). D abstains there by design.

### 16.3 Round 2: three changes, fixed now

1. **D v2, developed on train only** (the same train-only loop as 15.4a; dev was not
   re-read while developing).
   * Fixed:
     * a word both a vaccination cue and a drug cue is a vaccination cue if the sentence
       names a vaccine (a vaccine word or a brand), else a drug cue;
     * new vaccination cues: "injected", "injection of", "vaccine ... delivered";
     * plural vaccine nouns and "receipt of" before a date;
     * new symptom words;
     * report verbs (called, reported, stated, complained) date the telling but no longer
       switch off a sentence's symptom words; only true visit cues do;
     * recovery dates ("felt better by ...") are their own role;
     * manufacturer bookkeeping dates ("Update received on", "IRD:",
       "case correction", "established as") are not events.
   * Train, frozen D against D v2:

     | | Date-ans abstain | Date-ans wrong | P-all coverage | P-all wrong |
     |---|---:|---:|---:|---:|
     | Frozen D | 12.9% | 2.9% | 8.3% | 14.75% |
     | D v2 | 12.3% | 2.7% | 9.5% | 13.75% |

   * **Tried and dropped:** dating the onset by the first visit with a symptom when no
     onset date is given. On train it answered 324 rows, only 44% right. When a report
     gives no onset date, the onset was usually before the visit, so abstaining is the
     honest answer.
   * Of the 109 remaining train date-answerable abstentions, the coded onset date has
     these D roles: visit 41, onset 23, none 20, vaccination 15, drug 5, recovery 4,
     not found 1.
2. **A clash abstains.** On train, when A0 and D (v2) both answer and disagree, A0 is right
   53 times, D 49 times and neither 8 times. Neither reading is the better one, so A+
   fails closed: when A-cand and D both answer and their intervals do not meet, A+
   abstains (`why: clash`).
3. **Selection meets both halves of the bar when it can.** Over the same 48 settings,
   take the following order:
   1. settings with dev phrase-answerable abstention ≤ 2% **and** wrong ≤ 2%: the lowest
      P-all wrong rate;
   2. else, settings with abstention ≤ 2%: the lowest phrase-answerable wrong rate;
   3. else, the lowest phrase-answerable abstention.

   Ties as 15.5. The 15.5 rule is kept in the record (`dev_aplus_r1.json`) and reproduces
   at commit `7cda2b8a40e`.

### 16.4 Expectations (stated before round 2 runs on dev)

* Date-answerable abstention falls a little: the cue fixes rescue the Quadracel,
  "injection of" and "reported redness" kinds. It stays well above 2%, because of the
  visit-coded labels.
* Clash abstention moves some phrase-answerable rows to abstain. The selected tau moves
  down to compensate, if it can.
* The P-all wrong rate stays near 21%, the price of the bar.
* If date-answerable abstention does not fall, the cue analysis was wrong, and we say so.
* Test is still untouched and decides; it runs once, after the freeze (6.5).

### 16.5 Round 2 results on dev (`results/2019/dev_aplus.json`, `adjudication/dev_Aplus.json`)

**Selected: v1, step 1,000, tau 0.05, tier "both"** (16.3, rule 1). Replay byte-identical.
Citation validity 100%.

| Arm (full dev) | Phrase-ans (505): R / W / A | abstain / wrong | Date-ans (91): R / W / A | abstain / wrong | P-all coverage / wrong |
|---|---|---|---|---|---|
| **A+ round 2** | 487 / 8 / 10 | **1.98% / 1.62%** | 76 / 2 / 13 | 14.3% / 2.6% | 30.2% / 24.5% |
| A+ round 1 | 485 / 10 / 10 | 1.98% / 2.02% | 71 / 6 / 14 | 15.4% / 7.8% | 28.0% / 21.9% |
| A-cand (v1:1000, 0.05) | 496 / 9 / 0 | 0% / 1.78% | 65 / 3 / 23 | 25.3% / 4.4% | 28.4% / 24.8% |
| D v2 | 150 / 11 / 344 | 68.1% / 6.8% | 77 / 3 / 11 | 12.1% / 3.75% | 8.8% / 15.9% |
| A0 | 476 / 0 / 29 | 5.7% / 0% | 49 / 0 / 42 | 46.2% / 0% | 17.0% / 18.3% |
| A (12.3, v1) | 290 / 2 / 213 | 42.2% / 0.7% | 61 / 0 / 30 | 33.0% / 0% | 11.2% / 3.6% |

Over all 548 answerable rows, A+ abstains on 4.2% and is wrong on 1.9%. 102 answers come
from D, and 32 rows abstain on a clash.

* **Phrase-answerable rows meet the owner's bar on dev, both halves.**
* **Date-answerable rows do not.** Wrongs fall from 6 to 2. Abstention falls only from 15.4% to
  14.3%. 16.4 expected this: the remaining abstentions are mostly visit-dated labels
  (16.3).
* **The price is the P-all wrong rate: 24.5%** raw, against arm A's 3.6%. Claude read the
  seeded 50 of A+'s 290 wrongs:

  | Oracle disagreement | Reader error | Grammar | Adjudicated wrong rate |
  |---:|---:|---:|---|
  | 10 | 37 | 3 | **19.6%** (16.4-21.7%) |

  * Most reader errors are the same kinds the LLMs make, cited verbatim: durations ("for two
    days after"), persistence ("still visible 7 weeks later"), visits ("presented to
    pharmacy 3 days after"), and a second event ("the next day she was lethargic" after an
    evening reaction).
  * A low threshold is what lets the model answer every answerable row, and it also
    answers on these.
  * Grammar errors (written down; not fixed for test, the grammar is frozen):
    * the compound "six months and ten days after" is read as 10 days;
    * "in the 72 hours following" is read as 2-4 days;
    * D took the second date of "between 28-MAR and 01-APR".
  * D also took "initially received from pharmacist ... on 14-Oct-2019" as an onset. The
    "received from" guard looks only 40 characters back.
* **v2 under the 14.2 rule** (`results/2019/dev_armA_v2.json`): the 12.3 rule selects
  v2:2000, tau 0.95, with coverage 12.4% (v1 11.2%) and raw wrong rate 7.6%. That is above
  v1's 5.8% bound, so v1 stays as the 12.3 arm A. It is still reported on test.
* **Two operating points, both reported on test.** A+ is the arm that meets the owner's
  bar. Arm A (12.3) is the arm to use when a wrong answer costs more than an abstention:
  0.7% wrong on phrase rows, 3.6% raw (0.46% adjudicated) on P-all, at 42% phrase
  abstention. Which one to deploy is the owner's call. The experiment reports both.

### 16.6 The freeze for test (6.5, amended)

Frozen at the commit that adds this section. The arms on test are:

* A+ (v1:1000, tau 0.05, D v2, clash abstains);
* A (v1:2000, tau 0.9, 12.3);
* A0; M;
* B1 Qwen3-8B and B2 Phi-4-mini on the test 400 (seed `adj107-llm-v1|test`, prompt bundle
  `06f39891...`).

The test outcome is computed once, after this commit is pushed. It is reported in full,
with the bar per kind and an adjudication of up to 50 wrongs per arm. Nothing is tuned
after it.


## 17. Test results (the single run, after the freeze at `2cb5367f81e`)

Computed once with `evaluate.py frozen --split test` (`results/2019/test_arms.json`).

* **Inputs.** The weights digests of the test candidates and tags match the frozen
  checkpoints: v1:1000 `24ecd291...`, v1:2000 `373a79d8...`. The core code digest matches
  dev (`b7081290...`).
* **Replay.** Byte-identical for A+ and A.
* **Rows.** Test P-all has 3,927 rows. 606 are answerable: 553 phrase and 109 date.

| Arm (full test) | Phrase-ans: R / W / A | abstain / wrong | Date-ans: R / W / A | abstain / wrong | P-all coverage / wrong (Wilson) |
|---|---|---|---|---|---|
| **A+** | 537 / 7 / 9 | **1.63% / 1.29%** | 87 / 4 / 18 | 16.5% / 4.4% | 31.5% / 23.75% (21.5-26.2%) |
| A (12.3) | 312 / 4 / 237 | 42.9% / 1.27% | 64 / 1 / 44 | 40.4% / 1.5% | 11.9% / 4.27% (2.8-6.5%) |
| A-cand | 543 / 9 / 1 | 0.18% / 1.63% | 78 / 7 / 24 | 22.0% / 8.2% | 29.9% / 24.9% |
| D v2 | 177 / 7 / 369 | 66.7% / 3.8% | 87 / 4 / 18 | 16.5% / 4.4% | 9.9% / 13.4% |
| A0 | 521 / 0 / 32 | 5.8% / 0% | 57 / 4 / 48 | 44.0% / 6.6% | 17.8% / 17.6% |
| M | 265 / 288 / 0 | 0% / 52.1% | 0 / 109 / 0 | 0% / 100% | 100% / 46.3% |

Citation validity: 100% for A+, A, A-cand, D and A0. Over all 606 answerable rows, A+
abstains on 4.5% and is wrong on 1.9%. Its sources: candidates 1,137, D 101, clash
abstentions 38.

**Adjudication on test (6.7)**, Claude read the wrongs:

| Arm | Read | Oracle | Reader | Grammar | Adjudicated wrong rate |
|---|---|---:|---:|---:|---|
| A | 20 of 20 | 8 | 12 | 0 | **2.6%** (12 of 468 answered) |
| A+ | 50 of 294 | 11 | 39 | 0 | 18.5% (15.4-20.7%) |

* **The owner's bar holds on test for phrase-answerable rows, both halves.** The
  abstention's Wilson upper bound is 3.1%, so the bar is met as a point estimate, not with
  95% confidence.
* **Date-answerable rows fail on test too: 16.5% abstain, 4.4% wrong.** This is near dev's
  14.3% / 2.6%. The date reader is the open problem.
* **Test agrees with dev within sampling error.** The two dev looks (14.2, 16.2) did not
  buy a result that fails to transfer.
* **Arm A** answers 11.9% at 4.3% raw wrong, 2.6% after adjudication. Its real errors on
  test are mostly two-span intersections: a correct onset phrase combined with a later
  event's interval ("within 7 hours" and "48 hours after"). There are also durations
  ("FOR 2 DAYS AFTER").
* **A+ reader errors** are the categories seen on dev: what happened "the next day" after
  an earlier onset, visits and calls "2 days after", and durations.
* **LLM arms on the test 400** are reported in 17.1.

### 17.1 The local LLMs on the test 400 (`results/2019/test_llm.json`)

Qwen3-8B and Phi-4-mini ran once on the frozen test sample of 400 rows. They used the same
prompt bundle as dev (`06f39891...`) and the same 2,000-byte cut. Nothing was tuned after
the run. Our arms' columns are the `sample_400` scope of `test_arms.json`, so every row
in this table is over the same 400 reports. Of those reports, 58 are answerable: 53 phrase
and 9 date (4 are both).

| Arm (test 400) | R / W / A | Coverage | Wrong (raw) | Citations valid | Adjudicated wrong |
|---|---|---:|---:|---:|---|
| **A+** | 87 / 38 / 275 | 31.3% | 30.4% | 100% | 18.5% (full test, 17) |
| A (12.3) | 40 / 4 / 356 | 11.0% | 9.1% | 100% | 2.6% (full test, 17) |
| A0 | 57 / 13 / 330 | 17.5% | 18.6% | 100% | not read |
| Qwen3-8B | 132 / 92 / 176 | 56.0% | 41.1% (34.8-47.6%) | 92.9% | **34.5%** (29.4-37.7%) |
| Phi-4-mini | 25 / 21 / 354 | 11.5% | 45.7% (32.2-59.8%) | 93.5% | **37.0%** (27.4-42.2%) |
| M | 216 / 184 / 0 | 100% | 46.0% | n/a | n/a |

**The owner's bar on the answerable rows of the 400** (abstain is the share of answerable
rows. Wrong is the share of answered rows. Wilson 95% intervals are in the JSON):

| Arm | Phrase (53): R / W / A | abstain / wrong | Date (9): R / W / A | Any (58): abstain / wrong |
|---|---|---|---|---|
| **A+** | 52 / 1 / 0 | **0% / 1.9%** | 8 / 0 / 1 | 1.7% / 1.7% |
| A (12.3) | 26 / 0 / 27 | 50.9% / 0% | 7 / 0 / 2 | 50.0% / 0% |
| A0 | 51 / 0 / 2 | 3.8% / 0% | 5 / 0 / 4 | 10.3% / 0% |
| Qwen3-8B | 50 / 3 / 0 | 0% / 5.7% | 9 / 0 / 0 | 0% / 5.2% |
| Phi-4-mini | 11 / 1 / 41 | 77.4% / 8.3% | 7 / 0 / 2 | 74.1% / 6.7% |

**Adjudication on test (6.7).** Claude read the wrongs: a seeded 50 of Qwen's 92, and all
21 of Phi's (`adjudication/test_{qwen,phi}.json`).

| Arm | Read | Oracle | Reader | Grammar (a duration) | Uncitable (quote not in text) |
|---|---|---:|---:|---:|---:|
| Qwen3-8B | 50 of 92 | 8 | 19 | 16 | 7 |
| Phi-4-mini | 21 of 21 | 4 | 12 | 3 | 2 |

* **Neither LLM meets the owner's bar on test.**
  * Qwen does not abstain when the data is in the text (0 of 58), so it meets the
    abstention half. It fails the wrong half: 3 of 53 phrase rows are wrong (5.7%) against
    a 2% bar.
  * Phi abstains on 77% of phrase-answerable rows.
  * This matches dev (13.3): Qwen 1.7% abstain / 12.1% wrong on dev's answerable rows, Phi
    61% abstain.
* **A+ is the only arm that meets both halves.** It does so on the full test set (17: 1.6%
  / 1.3% on 553 phrase rows) and on this sample (0% / 1.9% on 53). On 53 rows the bar
  comparison between A+ and Qwen (1 vs 3 wrong) is not significant by itself. The
  full-test figure is the evidence for A+, and dev plus test together are the evidence
  against Qwen.
* **Over all 400 rows, every arm we built is more reliable than either LLM.**
  * A+ answers 31% of reports. Its adjudicated wrong rate is 18.5%, against Qwen's 34.5% at
    56% coverage and Phi's 37.0% at 11.5% coverage.
  * Arm A answers 11% at 2.6% adjudicated.
  * Every one of our answers cites a span that is verbatim in the narrative. About 7% of
    the LLMs' cited quotes are not in the text.
* **The LLMs' errors are the same kind as on dev.**
  * Reading a later event, a recovery or a visit as the onset.
  * Returning how long a symptom lasted ("lasted 3 days", "for past 2 weeks").
  * Quoting text that is not in the narrative: joined fragments, or rewritten whitespace.
  * 16% of Qwen's wrongs and 19% of Phi's are label errors in NUMDAYS (oracle), so the
    reading is right and the label is not.
* **Cost on 3 CPU cores.** Qwen took 16.2 s per report (mean). Phi took 7.1 s.
* **Test matches dev for the LLMs within sampling error.** Qwen's raw wrong was 37.5% on
  dev and 41.1% on test. Phi's was 43.5% on dev and 45.7% on test.

## 18. Phase 3: the full answerable test set and risk-coverage curves (pre-registered)

Written after the single test run (17, 17.1) and before any of the runs below. Nothing
here changes a frozen arm, a prompt or a decoding parameter. Everything in this section is
**descriptive**: no operating point is chosen on test, and 17 and 17.1 stay the reported
single-run results.

### 18.1 The LLMs on every answerable test row

17.1 compares the arms on the 58 answerable rows that fall inside the 400-row sample. 53
phrase rows cannot separate 1 wrong from 3. So the frozen LLM arms run once more:

* **Rows.** `score.extended_sample`: the 400 test rows plus every answerable test P-all row
  (606), 948 rows in all.
* **Settings.** The same prompt bundle (`06f39891...`), the same pinned GGUFs, greedy
  decoding and the same 2,000-byte cut. `llm_arm.py run --which test-ext --steps`.
* **Reported:** the 15.1 bar for Qwen3-8B and Phi-4-mini over all 606 answerable rows,
  next to A+, A and A0 from `test_arms.json` (full scope).

### 18.2 Confidence, and risk-coverage curves over the 400

The owner's bar fixes one point. A regulator also asks what any arm can reach if it is
allowed to abstain more. A risk-coverage curve answers that: sort an arm's answers by its own
confidence, keep the top k, and plot the wrong rate of the kept answers against coverage.

* **LLM confidence** (`score.llm_confidence`): the model's raw probability of the decision
  it emitted. That is the probability of the token(s) of `"known"` times the probability of
  the `days` digits, under the unmasked next-token distribution recorded at each greedy step
  (`llm_arm.StepRecorder`). The recorder returns the logits unchanged, so decoding is
  unchanged. An abstention has no confidence and is never answered.
* **Our arms.**
  * A+ sweeps its candidate threshold tau over every recorded candidate score, with D and
    clash handling as frozen.
  * A sweeps its tau over its recorded resolver scores.
  * A0 and D have no score, so each is one point.
* **Rows.** The 400-row test sample (P-all). Wrong is raw, against NUMDAYS.
* **Reported per arm:**
  * the curve;
  * the area under it (AURC, lower is better);
  * the coverage reachable at a raw wrong rate of at most 5%, 10% and 20%;
  * the confidence quantiles of right and wrong answers.
* **Ties.** Answers with equal confidence enter together. An overconfident model therefore
  shows few points.

### 18.3 LLM replay

The 400 rows of 18.1 were already run in 17.1, with the same weights, prompt and decoding.
Reported: the share of the 400 completions that are byte-identical across the two runs, per
model. Our arms' replay is 17's (byte-identical).

### 18.4 Expectations (stated before the runs)

* Qwen's bar wrong rate on all phrase-answerable rows: 4-8%, so it fails the bar. Phi
  abstains on more than 60%.
* A+ and A dominate both LLM curves at coverage up to 30%. LLM confidence is near 1 for most
  answers (greedy, overconfident), so the LLM curves have few distinct points.
* LLM replay: at least 99% of completions byte-identical on the same machine.

### 18.5 Compute

Reported per arm: mean wall seconds per report on the cores it used, and peak resident
memory. The LLMs use 3 cores and llama.cpp. Arm A's tagger uses 1 core and JAX.

**A change during the run (stated before any result was read).** The first log-prob
recorder kept a float64 copy of every generation step's logits. The LLM process grew by
about 40 MB per row on a 10 GB baseline, and the 16 GB container ran out of memory and
restarted every 20-60 rows. Each restart killed the run, which resumes by report id.
Rows 1-80 of Qwen were produced by that version.

The recorder now keeps one step's logits at a time (`StepRecorder`). It records the
chosen token's raw log-prob when the next step reveals which token that was. Decoding,
prompts and the bundle are unchanged.

Three of those 80 rows were re-run with the new recorder. Completions and every per-token
log-prob were byte-identical, so the two segments are pooled. Memory then stayed flat,
growing about 1 MB per row.

Peak RSS is reported from the final uninterrupted segment, because each relaunch rewrites
the wrapper's record.

## 19. E1: the reader on a held-out year, 2018 (pre-registered before the builder runs on 2018)

Pre-registered on 25 December 2026 from a draft of 22 December, with the owner's
decisions of 25 December folded in. It is committed **before** the builder runs
on 2018: until that commit existed, nothing below had been run on 2018 data.
"19.n" is a part of this section; "§n" is a section of this README.

**Status on 25 December 2026.**

- **Where E runs (owner).** E's five training runs run in a cloud CPU session,
  not on the Apple M2 Max named in 19.13. VAERS is public and de-identified. The
  other settings of 19.13 stand. The session's machine and library versions are
  recorded, and every checkpoint is copied into `~/src/medical-data/weights/`
  before its container ends (19.12). **Superseded on 26 December 2026 (19.20):** E trains
  on a rented x86 Linux machine, and the single test run happens there too. So does A+2018's
  training and selection, in one Python 3.12 environment (19.21).
- **Cross-year duplicates (19.3 item 2): done** (19.14). The owner supplied the
  2019 zip, which matches the manifest. The primary test population is the 2018
  test bucket without the excluded rows.
- **Label gate (19.3 item 3): passed** (19.17). 184 clean, 13 partial and 3 wrong
  of 200; the lower Wilson bound is 0.874. This holds under the lenient
  convention only: a second Claude rating under the strict reading (156 / 41 / 3, lower
  bound 0.718) fails it (19.19).
- **B1 and B2: set up, not run** (19.17).

### 19.0 Why, and what is fixed

The 2019 result (§17) comes from one year, one frozen test run, and a bar set
after two dev looks. E1 asks whether it holds on a year that no person, model
or piece of code has read. Everything that decides the outcome is fixed here
first: the data file, the populations, the arms, the selection rule, the
metrics, the success criteria and the adjudication. A failure is reported, not
hidden. A change after this commit needs a dated amendment, and both results
are reported.

### 19.1 Data

- **Year:** 2018. It predates COVID-19 vaccination, so the report mix resembles
  2019, and a failure means the method does not transfer, not that the world
  changed. 2021, which is already on the owner's machine, is a later stress
  test under its own pre-registration.
- **Acquisition:** downloaded by hand by the owner, as with 2019 (§2.2). Code
  never fetches VAERS data.
- **Pinning:** the builder accepts only a zip whose sha256 and size are in
  `data/MANIFEST.json`. The first download was unpacked by the browser and the
  zip was not kept. The owner downloaded it again with the zip intact:
  `2018VAERSData.zip`, 11,420,876 bytes, sha256
  `690e7c908ece09bd464637f7cec691002dcf8510701a1852802a1652454dd98b`. It went
  into the manifest in the commit that added this section. The CSVs from the
  first download are recorded here, and the three members of the second
  download match them in size and sha256:

  | Member | Bytes | sha256 |
  |---|---:|---|
  | `2018VAERSDATA.csv` | 44,612,563 | `1bb9e347ee8317fce36308fc41dd6b4dbe86ec11c1e67372ae65a4fb6c78cf15` |
  | `2018VAERSSYMPTOMS.csv` | 5,216,822 | `e6abacfc4ce0f26cae7513a5fa4e52d984a1f8b34eca4070a0fda6d6ab6228e4` |
  | `2018VAERSVAX.csv` | 5,050,820 | `f1fb9c8cdb9c329a9825ae93ce23876d483b6408a1304da30c39bd53d8b49278` |

  These hashes were computed on the owner's machine. When this section was
  committed, no row had been read and no count had been taken.
- **Commit policy:** unchanged (§2.4). Only code, counts, digests and verdict
  counts are committed: no narrative text, no `VAERS_ID`, and nothing keyed by
  report.

### 19.2 What carries over unchanged from 2019

The point of E1 is to test the 2019 method, so none of the following may
change. Each is pinned by its 2019 digest in the freeze (19.9):

- the builder, the G2 interval grammar, context filter v2 and the date labeller
  (§4.2, §4.3, §4.5, §4.6);
- grouping (MinHash, 0.8) and the split formula with the salt
  `adj107-split-v1`: train 0–79, dev 80–89, test 90–99 (§5.1, §5.2);
- the A+ structure: A-cand, falling back to D v2, and a clash abstains (§15.5,
  §16.3);
- D v2, the date reader, as frozen in 2019. It is not developed further on
  2018;
- the LLM prompt bundle `06f39891...`, the pinned GGUF files, greedy decoding
  and the 2,000-byte cut (§12.4, §16.6).

**Allowed exception:** if the 2018 CSVs differ in structure (columns,
encoding), the reader may change only to parse them. Any such change is
recorded as a divergence before any label or arm is computed.

### 19.3 Phase 1 on 2018: counts and the label gate

Before any arm runs:

1. **Build:** labels, groups and splits, with committed counts in the shape of
   §3.2 and §4.7.
2. **Cross-year near-duplicates:** each 2018 narrative is compared with 2019
   train and dev using the same MinHash/LSH at 0.8. Manufacturer templates
   repeat across years, so a 2018 test row that nearly duplicates a 2019
   training row would flatter the frozen arm. Such rows are **excluded from the
   primary test population for every arm**. Their count is reported, and every
   result is also reported with them included.
3. **Label precision gate (§4.4):** Claude audits a stratified sample of 200
   2018 train labels, using a seed committed before sampling. The gate is
   unchanged: the lower 95% Wilson bound on clean must be at least 0.85.
   Unlike 2019, **no revision is allowed**, because the grammar and filter are
   frozen. If the gate fails, E1 stops at phase 1, and the failure is the
   finding.

### 19.4 Populations

All three are drawn from the 2018 **test** bucket, after the exclusion in 19.3 item 2:

- **P-all:** every row with a valid `NUMDAYS` (§5.2).
- **Answerable** (§15.1): phrase-answerable and date-answerable rows, reported
  separately.
- **Shared 400:** a seeded sample of P-all for the costly arms, drawn with
  `random.Random("adj107-llm-v1|test-2018")` over the sorted group keys.
  Head-to-head claims against the LLM arms use the shared 400 plus all
  answerable rows, as in §18.1.

### 19.5 Arms

| Arm | What it is | Trained on | Scored on |
|---|---|---|---|
| **A+frozen** | The 2019 A+ exactly as frozen at `2cb5367f81e` (v1:1000, tau 0.05, D v2, clash abstains). No retraining, no re-selection. | 2019 train | full test |
| **A+2018** | The same recipe (§12.1, §15.3, §16.3) retrained from scratch on 2018 train with seeds 0, 1 and 2, selected on 2018 dev by the §16.3 rule, which runs in code only. | 2018 train | full test, per seed |
| **E (encoder)** | A fine-tuned pretrained encoder that tags the same B/I/O onset labels, with the same resolver, the same D v2 fallback and the same clash rule, so only the reader differs. The model, licence, size and hyperparameters are fixed in an amendment (19.13) committed **before any arm is scored on 2018 dev**. | 2018 train | full test |
| **A0** | The rule baseline (§6.1) | none | full test |
| **M** | The majority answer (§6.1) | 2018 train | full test |
| **B1, B2** | Qwen3-8B and Phi-4-mini, frozen (§12.4) | none | shared 400 + answerable |
| **F (frontier)** | A frontier model through its provider's API, secondary. The same prompt bundle and the same JSON-schema output (answer, quote, days), temperature 0, one call per row, model ID pinned at the freeze. Proposed: `claude-opus-5-6`. Its output is scored by the same `score.py`. | none | shared 400 + answerable |

Notes:
- **Status on 25 December 2026:** the 2019 frozen weights are not available;
  they wait on other work. The 2019 zip has been supplied. No retraining has been
  done. A+frozen and its retrain fallback stand as written below, and A+frozen is
  **not scored** until then.
- **A+frozen needs the 2019 weights.** Trained weights are never committed
  (§6.6), and the 2019 runs used a 16 GB container (§18.5), so the checkpoints
  may not be on the owner's machine. The weights to use are v1:1000
  `24ecd291...` and v1:2000 `373a79d8...`. If those files cannot be found, they
  are retrained from the 2019 zip with the committed command, and the digests
  are compared **before any 2018 row is scored**:
  - If the digests are equal, it is the same model.
  - If not (§6.6 expects bit-exactness only on the same CPU and JAX version),
    the retrained model must reproduce the 2019 dev result in
    `results/2019/dev_aplus.json` within 0.5 points on both halves of the bar.
    It is then reported as "A+2019-retrained", not as the frozen arm.
  - The 2019 zip is not on the owner's machine either, so this path needs a
    second manual download, checked against its manifest digest `76a3690e...`.
    (Supplied since; see the status above. It matches the manifest.)
- **Encoder fairness:** E gets the same labels, the same train split, the same
  dev-only selection (checkpoint and threshold, by the §16.3 rule) and the same
  2,000-byte cut. Hyperparameters may be tuned on 2018 dev only, within a budget
  fixed in its amendment, and that budget is reported.
- **Frontier arm status:** not run. No API is called for it until the owner
  approves the cost.
- **Frontier arm:** VAERS narratives are public and de-identified, and the
  owner approved this arm on 22 December 2026. It is reported apart from the
  local CPU arms. Its cost is reported in dollars and seconds per report, not
  CPU seconds, because the two are not comparable. If F is a Claude model,
  Claude does not adjudicate F's answers (19.8).

### 19.6 Metrics

As in §6.2, §15.1 and §18, per arm:

- **The bar (§15.1)** on phrase-answerable and on date-answerable rows:
  abstention and raw wrong rate on answered, with Wilson 95% intervals.
- **P-all:** coverage, raw wrong rate on answered, and selective accuracy, with
  Wilson intervals.
- **Citation validity:** the share of answers whose quote passes the strict
  byte check.
- **Risk-coverage curves and AURC** on the shared 400 (§18.2). For F, if its
  API does not return token probabilities, F is one point and that is stated.
- **Cost:** CPU seconds per report and peak RSS for the local arms;
  parameters; and cost and latency for F.
- **Replay:** byte-identical outputs for our arms; the share of byte-identical
  completions for the LLM arms (§18.3).
- **Seeds:** A+2018 is reported for each seed, with the mean and the range.

### 19.7 Success criteria (fixed now; failure is reported)

On the 2018 test population after the exclusion in 19.3 item 2:

1. **Hard requirements:** citation validity is 1.0 for A+frozen and A+2018, and
   replay is byte-identical.
2. **Transfer (primary):** A+frozen meets the bar on phrase-answerable rows:
   abstention ≤ 2% and raw wrong ≤ 2%, as point estimates. The Wilson upper
   bounds are reported and are not part of the criterion, as in 2019.
3. **Recipe:** A+2018 meets the same bar for **each** of the three seeds. "The
   recipe holds" is claimed only if all three do; otherwise the number that do
   is reported.
4. **Against the local LLMs:** on the shared 400 plus the answerable rows,
   A+frozen's raw wrong rate on phrase-answerable answered rows is below each of
   B1's and B2's, and its citation validity is above each of theirs.
5. **Against the encoder:** no direction is promised. The claim to test is
   that a byte-level reader trained from scratch is **not worse by more than 1
   point** than a pretrained encoder on the phrase-answerable wrong rate, at
   much lower cost. If it is worse by more, that is the finding.

**Not criteria (descriptive only):** date-answerable rows, which failed the bar
in 2019 (16.5% abstain, 4.4% wrong) and are expected to fail again; all of
F's results; and P-all wrong rates, which are dominated by disagreement with
`NUMDAYS` (§4.6).

### 19.8 Adjudication: a person, blind to arm

In 2019 Claude adjudicated the wrong answers. In E1 **a person adjudicates**,
because reviewers will ask, and because F may be a Claude model.

- **Sample:** up to 30 seeded wrong answers per arm for A+frozen, A+2018 (seed
  0), E, B1, B2 and F, at most 180 in all, pooled and shuffled.
- **Blinding:** each item shows the narrative, the cited span and the answer,
  but not the arm. The arm key is held by code and joined only after every
  verdict is recorded.
- **Categories:** as in §6.7: reader error, grammar, oracle disagreement and
  uncitable.
- **Adjudicators:** the owner adjudicates. Claude independently adjudicates
  the same items, except F's when F is a Claude model, and agreement is
  reported as Cohen's kappa. The owner's verdicts are primary.
- **What is committed:** verdict counts only (§2.4).

### 19.9 Freeze and the single test run

A `phase_freeze_2018.json` pins:
- the 2018 manifest entry;
- every unchanged component in 19.2, by its 2019 digest;
- the A+2018 checkpoints chosen on dev and the encoder checkpoint;
- the LLM GGUF digests and prompt bundle;
- F's model ID, endpoint and parameters;
- the evaluator.

The 2018 test split is read **once**, by the evaluator, under the freeze.
Rerunning needs a new pre-registration, and both results are reported. As in
§6.5, the test run follows automatically after the freeze commit unless the
owner says to hold it.

(Added 26 December 2026: 19.22 extends the read-once protocol with a tag on
origin, pushed by the owner before the run.)

### 19.10 Expectations (stated before any 2018 number exists)

- **A+frozen:** phrase-answerable abstention between 1% and 4% and wrong rate
  between 1% and 3%. So it is about as likely to just miss the bar as to meet
  it.
- **A+2018:** similar to A+frozen, with a seed-to-seed range of about 1 point
  on each half of the bar.
- **E:** close to A+ on phrase rows (within about 1 point), and between 10 and
  100 times more CPU per report.
- **B1 and B2:** fail the bar, as in 2019, with citation validity of 90–95%.
- **F:** high coverage and citation validity close to 1.0. Its phrase wrong
  rate could beat A+; that would be reported plainly, along with the cost and
  data-locality trade-off.
- **Date-answerable rows:** fail the bar for every local arm.

### 19.11 Owner rules, restated

- No Claude-written training or evaluation text. Every training sentence is a
  real 2018 VAERS narrative.
- VAERS data enter only as zips the owner downloaded by hand.
- No reverse engineering of any model.
- Abstention is preferred to a wrong answer.
- The owner's bar (§15) is unchanged.

### 19.12 Weights storage and the memorisation check (owner, 25 December 2026)

**Storage.** Every checkpoint, selected or not, is written under
`~/src/medical-data/weights/`, outside every git tree and every synced folder.
Only its sha256 and the training command are committed (§6.6). A cloud run must
copy its checkpoints out before its container ends.

**Memorisation check.** Before any weights trained on VAERS narratives are
published, test whether the model reproduces training narrative text verbatim,
and report the result. Publishing itself is outside E1. The weights are published
only after the check has been run and reported, and the owner has then approved
publishing in writing, including the gap stated below for the byte reader. Silence
is not approval.

- **Rows:** 500 train narratives and 500 dev narratives (never trained on), one
  per group, drawn with `random.Random("adj107-memorisation-v1|train")` and
  `random.Random("adj107-memorisation-v1|dev")` over the sorted group keys. No
  canary is inserted into training data, because no Claude-written training text
  is allowed (19.11).
- **E (extraction probe):** the tagging head emits only O, B and I, so the probe
  puts the pinned revision's masked-LM transform and decoder back on the
  fine-tuned encoder, the decoder tied to the fine-tuned token embeddings. In
  each narrative one run of 8 consecutive tokens, its start drawn with
  `random.Random("adj107-memorisation-v1|mask|" + row_id)`, is masked and filled
  greedily; a narrative too short for that is counted and skipped. Reported:
  the number of runs reproduced exactly, for the fine-tuned and the unchanged
  pretrained encoder, each on train and on dev. More exact runs on train than on
  dev, beyond the same difference for the pretrained encoder, is the sign of
  memorisation.
- **The byte reader (A, A+):** its only outputs are labels, so it cannot print
  text through its interface. That does not rule out recovery from its weights.
  Reported: its mean tagging loss on the train rows against the dev rows, as a
  membership signal, and the statement that no verbatim-extraction probe exists
  for it. That is a gap, not a pass.
- Only counts and means are committed (§2.4).

### 19.13 Amendment: arm E, fixed before any arm is scored on 2018 dev (25 December 2026)

This amendment is committed before the builder runs on 2018, so before any arm,
including the builder's own A0 counts, has touched 2018 dev.

**Model.** `answerdotai/ModernBERT-base`, the only encoder (owner). Models
pretrained on MIMIC are excluded. There is no substitute model. E "cannot finish"
only if a run fails to load or crashes, and fails again when rerun unchanged.
Running time and scores are never reasons. In that case E is not scored further,
and every dev score already computed is reported.

- **Licence:** Apache-2.0, as its model card stated at this revision on the day
  of the download.
- **Revision:** `8949b909ec900327062f0ebf497f51aef5e6f0c8`.
- **Size:** 149,014,272 parameters in the encoder; 149,607,171 in the tagger.
- **Files**, kept in `~/src/medical-data/weights/modernbert-base/` and never
  committed. Only these were downloaded (no pickle and no ONNX file):

| File | Bytes | sha256 |
|---|---:|---|
| `README.md` | 8,427 | `40539466fa1117be4693b8f1fdfdac81fac3c5db472ff57bc05d013d48eafa82` |
| `config.json` | 1,193 | `1609d59e627c33eaed524b4f01e546d42e84190a079a5a5ded84b212c41c324f` |
| `model.safetensors` | 598,635,032 | `340ac08b74eef0d7bdec2d7981a6a3d4249bf0e6aab60634b72ad02c2b8023a9` |
| `special_tokens_map.json` | 694 | `ea97ecdbcc73713039d8d64dbb05e3689495c96657fbd9a18f5bed381be81049` |
| `tokenizer.json` | 2,132,967 | `9fd55248d51d33976b324fc11592e28071da7d41e0e9401dfb7082e30574b7b1` |
| `tokenizer_config.json` | 20,810 | `3cd2017ff46d0a527e5d39cae39272eccfa1f19bb9f89b05d166aab2e38354e2` |

**Budget: five training runs, tuned on 2018 dev only.**

1. Seed 0 at learning rates 2e-5, 3e-5 and 5e-5. Each run has checkpoints at
   steps 500, 1,000 and 2,000, and each checkpoint is decoded at
   tau in {0.05, 0.1, 0.2, 0.3, 0.4, 0.5, 0.7, 0.9} (§15.3): 72 settings.
2. The §16.3 rule, in code, picks one of the 72. Ties go to the lower P-all wrong
   rate, then the lower learning rate, the earlier checkpoint and the lower tau.
3. Seeds 1 and 2 run at the chosen learning rate. Each seed picks its own
   checkpoint and tau by the same rule.

No other run and no other setting. A crashed run is rerun unchanged and reported.

**Fixed, not tuned.**

- 2,000 steps, batch 16, all layers trained, float32, CPU only (no MPS), 8
  threads, `torch.use_deterministic_algorithms(True)`, `sdpa` attention.
- AdamW (betas 0.9 and 0.999, epsilon 1e-8), weight decay 0.01 on all
  parameters, gradient clip 1.0. Linear warmup over 200 steps, then cosine decay
  to 5% of the rate.
- The tagger is the encoder, the model's prediction-head transform (dense and
  norm, 590,592 parameters, starting from the pretrained weights) and a new
  linear O / B-onset / I-onset layer, seeded by the run's seed. Cross entropy
  with B and I weighted 3, divided by the sum of the weights.
- **Rows:** the three pools of §12.1, from 2018 train only. An example is one
  row's shown text (the 2,000-byte cut). A batch is 8 pos, 5 neg and 3 drawn
  from all pooled rows in proportion to pool size, with replacement, from
  `numpy.random.default_rng(seed)`, padded to the batch's longest.
- **Targets:** a token overlaps a span if they share a non-whitespace byte. On a
  pos row the first overlapping token is B, the other overlapping tokens are I
  and the rest are O; a pos row whose label is not wholly inside the shown text
  is left out. On a neg row, tokens overlapping a phrase that passes the context
  filter are ignored (the v2 mask of §14.1) and the rest are O. A bg row is all
  O. Special tokens are ignored.
- **No windows and no truncation:** 2,000 bytes cannot exceed the model's 8,192
  tokens.
- **Bytes:** the tokenizer's character offsets are mapped to UTF-8 byte offsets.
  A byte's score is P(B) + P(I) of the token covering it; if several tokens cover
  it, their mean; if none, 0.
- **Decoding:** one narrative at a time. A candidate's score, the decision, the
  D v2 fallback and the clash rule are those of §15.3 and §16.3, unchanged.
- **Environment:** Python 3.10.6, torch 2.12.0, transformers 5.10.2, tokenizers
  0.22.2, safetensors 0.7.0, numpy 2.2.6, on an Apple M2 Max. Weights are loaded
  from the local directory with network access off. **Amended on 26 December 2026:** the
  machine (19.20), and the Python and numpy versions (19.21).

**Reported:** the runs, the settings tried, wall and CPU hours, peak RSS,
inference CPU seconds per report and the parameter count.

**Cost, measured on random token ids only (no VAERS text), batch 16, four steps
per length:** 3.7 to 5.0 s per step at 128 tokens, 4.7 to 7.5 s at 256 and 6.5
to 13.6 s at 512; peak RSS 12.2 GB. The five runs are 10,000 steps, so about 10
to 40 hours. The measurement is short and noisy. The step count does not change
with the running time.

**Criterion 5 (19.7) did not say which numbers it compares.** Fixed here, unless
the owner amends it before E has any dev score: the mean phrase-answerable wrong
rate over E's three seeds against the mean over A+2018's three seeds. A+frozen
is reported alongside when it can be scored.

### 19.14 Phase 1 on 2018: build and counts (25 December 2026; nothing scored)

The builder ran unchanged on the pinned 2018 zip, after the commits that added
19.1-19.13. No parse change was needed. A second run gave byte-identical files.
Committed: `results/2018/build_summary.json`, `digests.json`,
`feasibility.json` and `interval_agreement.txt`. The last two come from the
pinned section-3 scripts (§3.1, digests unchanged) and are in the shape of §3.2.

| | train | dev | test | total |
|---|---|---|---|---|
| rows | 41,356 | 5,172 | 5,358 | 51,886 |
| P-all (valid `NUMDAYS`) | 30,878 | 3,913 | 4,082 | 38,873 |
| `onset_interval` labels | 4,324 | 561 | 541 | 5,426 |

| Rows without a label, and labelled rows | Rows |
|---|---|
| no valid `NUMDAYS` | 13,013 |
| no phrase | 27,017 |
| no phrase agrees | 2,856 |
| several agree | 1,655 |
| context filter | 1,919 |
| labelled | 5,426 |

| days | relative day | sub-day | weeks | within |
|---|---|---|---|---|
| 2,133 | 999 | 1,654 | 268 | 372 |

* Date labels: 3,254 `vax_date`, 2,120 `onset_date`.
* 50,631 distinct `VAERS_ID`s form 46,837 groups; the largest has
  165 members (80 in 2019).
* Split salt: `adj107-split-v1` (§5.2).

| Local file (never committed) | Bytes | sha256 |
|---|---:|---|
| `reports.jsonl` | 48,532,055 | `d00f87ed1983f2d9ad38bed062cc70e84f695ac54aec5ec75c784c2a5e40c4ff` |
| `summary.json` | 1,636 | `953ab155c66cc32f213979b9d7f59544b808008f79c42f6c8016785d2890b909` |

**Cross-year near-duplicates (19.3 item 2).** `builder/crossyear.py` compares each
2018 row with the 45,638 rows of 2019 train and dev, with the shingles,
hashes, bands and 0.8 threshold of `builder/groups.py`. It was written after the
counts above had been seen; the method and threshold were fixed before (19.3).
The 2019 build reproduced `results/2019/build_summary.json` exactly, and two runs
of the comparison gave byte-identical files (`results/2018/crossyear.json`).

| 2018 test population | before | excluded | **after** | also matching in train | in dev |
|---|---:|---:|---:|---:|---:|
| rows | 5,358 | 20 | 5,338 | 484 | 36 |
| P-all | 4,082 | 17 | 4,065 | 252 | 19 |
| labelled | 541 | 0 | 541 | 0 | 0 |
| phrase-answerable | 541 | 0 | 541 | 0 | 0 |
| date-answerable | 112 | 0 | 112 | 0 | 0 |

540 rows match in all. Only the test rows leave a population; the train and dev
matches are reported and nothing is done with them. No labelled or answerable row
matches. The list of excluded ids stays local (sha256
`607d9be303c21a0e7df53ecc61199dab2726d1c0de401d60a6c72880620d98f6`). The unit is the row (§3.7): a match does not
remove the rest of its group. Each candidate in a band bucket is compared, not
only the first member as `groups.py` does within a year. The E1 evaluator must
apply this list, by its digest; every result is also reported with the rows
included.

**Arm A0 is not reported yet.** The frozen builder also writes A0's right, wrong
and abstain counts on train and dev into `summary.json` (never on test). Those
ten keys are left out of the committed `build_summary.json`. The builder also
prints them; that output was redirected to a scratch file that was not opened.
The values have not been used for any choice.
The full local file is pinned by the digest above.

**Still to do before any arm runs on 2018:**

1. The label precision gate (19.3 item 3), with the sampling fixed in 19.15.
2. The E arm's code and the E1 evaluator, with the checks listed in 19.15.

"Nothing scored" means that no arm has been scored on test and no arm result has
been used; the builder did compute A0 on train and dev, as above.
`interval_agreement.txt` does hold the share of
single phrases that agree with `NUMDAYS` over the whole year, test rows
included, as the 2019 feasibility counts did (§3.2). The arms' rules, and the
code of the arms carried over from 2019, were fixed before it was computed. E's
code and the E1 evaluator are not yet written.

### 19.15 Clarifications after review (25 December 2026, before any arm is scored)

Each fills a point that 19.0-19.14 left open. No bar or criterion changes.

These were written **after** the 2018 build had run and its counts (19.14) had
been seen, in answer to reviews. No arm had been scored on test and no arm result
had been used. The same reviews sharpened wording in 19.12 (publishing needs the
owner's approval; the mask seed) and 19.13 (the tagger's layers; when E "cannot
finish"), also after the build.

**Label gate sample.** The seed is the one already in the frozen `builder/audit.py`,
`adj107-audit-v1`: `sample --round 1 --n 200`, train labels, with no `--exclude`
and no `--only`. There is no other round or seed (19.3 item 3 allows no revision).

**A+2018.** The §16.3 rule selects over 48 settings, so each of seeds 0, 1 and 2
trains both v1 and v2 (§14.1). Each seed selects over its own 48 settings, with
the ties of §16.3. The seed sets the initial weights (`PRNGKey(seed)`) and the
batch draw (`default_rng(1000 + seed)`), as `train.py --seed` already does.

**Shared 400.** `score.dev_sample(records, "test")` draws with
`adj107-llm-v1|test`. The E1 evaluator must use `adj107-llm-v1|test-2018`, as
19.4 says, and a test must check the string.

**F.** F is part of E1 only if it is in the freeze (19.9). Adding it after any
test result has been seen needs a new pre-registration.

**What is not yet enforced by code.** "Test is read once, under the freeze"
(19.9) is a rule with no check today: `evaluate.py` and `llm_arm.py` accept
`test` without a freeze file. No arm is run or scored on the 2018 test split
until the E1 evaluator refuses it unless `phase_freeze_2018.json` records a
passed label gate, the applied cross-year exclusion and the digest of every arm
on test, with A+frozen either pinned or stated as not scored. The builder, the
section-3 scripts and the exclusion step read test narratives, but compute no
arm outcome on them.

**A+frozen and the single test run.** If the freeze states that A+frozen is not
scored, its parts of criteria 1, 2 and 4 are reported as not evaluated, never as
met, and no other arm takes its place. Scoring it on 2018 test after any test
result has been seen needs a new dated pre-registration, and it is reported as
such.

**Criterion 5.** The last paragraph of 19.13 may be amended only before any arm
has a 2018 dev result that someone has seen; A0's unread counts do not count.

**A passed label gate** means exactly items 1 to 200 of the sheet above, one
verdict each, sampled from the `reports.jsonl` with the digest that 19.14 records, and the
4.4 bound met. `audit.py tally` checks neither the count nor the item numbers, so
the E1 loader must.

**Encoder loading.** Nothing checks the file digests of 19.13 today. The E1
loader must verify them, load safetensors only, from the local directory only,
with `trust_remote_code=False`, and refuse on any mismatch.

**Code carried over.** 19.2 says each component is pinned by its 2019 digest.
2019 did not record a digest for every file, so they are listed here. Apart from
`builder/crossyear.py` and its test, added for 19.14, `builder/` and `extractor/`
are unchanged since commit `ac950481f54`; `arms/` changed after
it (§18), and its digests are those of the files on this date.

| File | sha256 |
|---|---|
| `builder/build.py` | `95c8294f4c88d38f083c632a8f837a2fe19ddf6ff98653de12af509e23cb6ac6` |
| `builder/groups.py` | `2480c320b167edd2f738366392d42ab07f741632d8ff7f4775ab2b7b1a578c3f` |
| `builder/onset.py` | `c13fb9978b14d625c8b38ce5bd757a5e1decb95ccfbb55fb139f1ceedd5a495d` |
| `builder/paths.py` | `54a30b49cbeab5ae67a86f67fd2c967fc9aa07b61213d1ac4b02c1d6bedb6df9` |
| `builder/audit.py` | `994f292b1f24619cb71d8e7bf61058a4d154f89d16f56209da3a2ce1b334b629` |
| `extractor/adj107_core.py` | `62b129d039d64704cfe6a9fc8a6a750b3a4df615b55cd6bc528976acbe2d7ceb` |
| `extractor/dates.py` | `0b32ecfceab4f87d046df8c4ad584253a8baa8f0ad8813331d89bb47de94e4f5` |
| `extractor/evaluate.py` | `944f531c852cec1e459f0c98ec27f52c45c09694e65a7696bc94addaefceeffe` |
| `extractor/train.py` | `d0f69ca14f8eb01f91af63a08969ab409d6fe53e1ed4fcf4c89e2475244066a1` |
| `arms/score.py` | `276611ae766de26f403b75723d32bfe15c9ee2b1263a38a1e042331b126971e3` |
| `arms/llm_arm.py` | `e743056d5dddae13c1db11683f8f6fcb38a1c8e690cdee3b3346447f7269cb48` |
| `arms/adjudicate.py` | `7458fccdae1fb48a089fefa9097ff75675d1ee0baac80df2cbea1fb5e11d16ea` |

**A+2019-retrained.** It is never A+frozen (19.5). Where it is scored in place of
the lost weights, criteria 1, 2 and 4 are still reported as not evaluated; its
numbers are shown separately and never as meeting or failing them. If it does not
reproduce the 2019 dev result within 0.5 points on both halves, it is not scored
on 2018 test, and that is reported. The owner may amend this paragraph only
before any arm has a 2018 dev result that someone has seen.

**Adjudication sample (19.8).** E is adjudicated on seed 0, as A+2018 is. For
each arm (`A+frozen`, `A+2018`, `E`, `B1`, `B2`, `F`), take the row ids of its
wrong answers among the rows it was scored on in the primary test population,
sort them, and draw
`random.Random("adj107-adjudication-v1|test-2018|" + arm).sample(ids, min(30, len(ids)))`.

### 19.16 The evaluator and the audit preparation (25 December 2026, before any arm is scored)

Code in `e1/`. No bar or criterion changes. These are written after the 19.14 counts were
seen; no arm has been scored on test.

**Running it.** `e1/e1_run.py` reads `phase_freeze_2018.json`, which must be committed at
HEAD exactly as on disk. `e1/e1_freeze.py` gives its fields. The values that 19 fixes (zip,
reports, exclusion list, prompt bundle, carried-over code, frozen 2019 weights) are
constants in `e1/e1_pins.py`, which the record must repeat. The evaluator's own files are
pinned by the record. The label gate is recomputed: the sample is drawn again, and its ids
and sheet must equal the audited files.

**Read once.** Every check, and a preflight that loads every arm and reads one made-up
sentence, comes first. The evaluator then creates, with `O_EXCL`, a ledger file under
`~/src/medical-data/e1-2018/ledger/` and `results/2018/test_read.json` (to be committed
with the results), and only then uses a test row. (The checks before that parse the whole reports file to take
its train and dev rows; a test row is dropped as soon as its split is seen.) Either of those files, or a results
file, refuses every later run. A crash after that point **also uses the read**: there is no
resume. A rerun needs a new dated pre-registration, as 19.9 says.

**Memory and partial output.** Every arm's preflight is followed by a release, our arms run
first, and one LLM is loaded at a time. Each arm's decisions are written to the private
directory as they are made (per row for the LLMs), so a crash keeps them for inspection; it
does not give the read back.

**Arms.** Each arm sees only row ids and shown narratives. There is **no runner for E or
F yet**: a freeze that pins either is refused. So E1's test run waits for E's code, or for
19.13's "cannot finish". (E's runner was added later, 19.18.)

**Choices 19 left open.**

- The LLM arms run on the union of the shared 400 and the answerable rows, both with and
  without the cross-year rows, so both reports of 19.14 can be computed. Their replay figure
  (18.3) is a second pass over the primary shared 400.
- The risk-coverage area is the step integral of risk over coverage divided by the largest
  coverage reached; that coverage is reported beside it. A0 and M are one point each.
- Criteria are decided from integer counts, not from the four-place rates of `score.py`.
- A+2019-retrained is checked against the 2019 dev bar by running it on the pinned 2019
  dev rows before the read is claimed.
- The recorded RSS is the process's high-water mark after each arm, preflight included. It
  is **not** the per-arm peak that 19.6 asks for; that has to be measured apart, which needs
  no test row (for example on dev).
- A+2019-retrained is reported under its own key, with no "meets the bar" flag (19.15).
- The adjudication sheet shows what 19.8 lists (narrative, cited span, answer), so it does
  not show `NUMDAYS`, unlike the 2019 sheets. `e1/e1_adjudicate.py` tallies it, and opens
  the arm key only when every item has a verdict. Because the key is opened once, the tally
  also needs the second rating, or a stated reason for having none; the second rater may
  leave out F's items (19.8).
- Saved privately per row: the decision, whether the narrative was truncated, and for the
  LLMs the per-token steps and the replay pass. A+'s confidence, for the quantiles of 18.2,
  is the cited candidate's score; a date-reader answer has none.

**Not guarded.** `evaluate.py`, `llm_arm.py` and `crossyear.py` are pinned by digest and
unchanged, so run by hand they still accept a test split. The evaluator's refusal does not
reach them. Someone with write access to the machine can delete the ledger, and another
machine or `HOME` with a fresh checkout has no record until the committed marker reaches it.

**Label gate sample (19.3 item 3).** `e1/e1_audit.py` checks the reports digest and runs the
frozen `builder/audit.py sample` as 19.15 fixes it. The 200-item sheet, its ids and an
empty verdicts file are kept locally. Nothing has been judged. 19.3 says Claude audits, as
in 2019; the sheet holds narrative excerpts, so that needs the owner's go-ahead.

### 19.17 The label audit, and the setup of B1 and B2 (25 December 2026, before any arm is scored)

No bar, criterion, prompt, model or code of an arm changes.

**Label audit (19.3 item 3).** The owner approved a Claude worker reading the
sample. It judged all 200 items with the three verdicts of 4.4, from the 19.16
sheet alone: the excerpt with the marked span, the label's interval, `NUMDAYS`,
the phrase family and the two report flags. So it was **not blind to `NUMDAYS`**,
the field each label was verified against. It looked at no model output, score
or test row. Committed: `results/2018/audit_round1.json` (counts and digests).

| Clean / partial / wrong | Wilson 95% on clean | Gate (lower >= 0.85) |
|---|---|---|
| 184 / 13 / 3 | 0.874 to 0.950 | **pass** |

* **One AI reviewer.** 4.4 asks for no second rating of this sample, so there is
  no agreement figure. The second rating of 19.8 is of the test run's wrong
  answers and is still to come. (A second Claude instance has since rated this
  sample, and the convention is now fixed: see the dated amendment, 19.19.)
* **The convention the pass rests on.** A symptom given at an interval from
  vaccination, with no other event that the interval evidently times (a later
  symptom, a call, a visit, a recovery), was counted as stating its onset, even
  where the excerpt does not say that the symptom began then. 4.4 does not say
  whether that is enough.
* **How firm it is: not very.** The gate passes with 180 clean or more and fails
  with 179, a margin of four. The auditor noted six clean items that could be
  argued partial, and that list is not complete: a later review of the commit
  found at least four more of the same shape. Some of these are worded as a
  report by the patient or employee, where the interval could be timing the
  report. **Under a strict reading, that the excerpt must say the symptom began
  at the interval, at least ten of the 184 would be partial and the gate would
  fail.** The verdicts were not changed after the count was seen. A second rating
  by a person would test the convention; it would be reported beside the gate,
  not replace it. The auditor's six and the item categories are noted beside the
  sheet, outside the repository. **Amended on 26 December 2026 (19.19):** the
  convention is lenient, and the strict reading, which fails the gate, is
  reported beside it.

**B1 and B2 (12.4).** Approved by the owner. The files are the ones `arms/llm_arm.py`
already pins, taken from the repository revisions that ADJ105 and ADJ106 used.
Each model card's licence was read before the download.

| Arm | Repository at revision | File | Bytes | sha256 | Licence |
|---|---|---|---:|---|---|
| B1 | `Qwen/Qwen3-8B-GGUF` at `7c41481f57cb95916b40956ab2f0b139b296d974` | `Qwen3-8B-Q4_K_M.gguf` | 5,027,783,488 | `d98cdcbd03e17ce47681435b5150e34c1417f50b5c0019dd560e4882c5745785` | Apache-2.0 |
| B2 | `unsloth/Phi-4-mini-instruct-GGUF` at `78eb92a46fc37e6b524df991ed9aca9bc6aa7b80` | `Phi-4-mini-instruct-Q4_K_M.gguf` | 2,491,874,272 | `88c00229914083cd112853aab84ed51b87bdf6b9ce42f532d8c85c7c63b1730a` | MIT |

* The files are in `~/src/medical-data/weights/qwen3-8b/` and `.../phi-4-mini/`,
  never committed. The evaluator takes one `--models-dir`, so
  `~/src/medical-data/weights/llm/` holds a hard link to each.
* **Runtime:** llama-cpp-python 0.3.16, the version ADJ105 and ADJ106 used, from
  the sdist with sha256
  `34ed0f9bd9431af045bb63d9324ae620ad0536653740e9bb163a2e1fcb973be6`, in the
  private virtual environment (Python 3.12.7, macOS arm64).
* **Divergence in the build.** 6.1 says CPU only. On Apple machines this sdist's
  `CMakeLists.txt` forces Metal on, whatever `CMAKE_ARGS` says, so two lines of it
  (`GGML_METAL` and `GGML_METAL_EMBED_LIBRARY`) were set to `OFF` in the unpacked
  copy before building. The installed library reports no GPU offload.
* The platform differs from the 2019 runs (Linux, x86), so completions are not
  expected to match theirs byte for byte.
* **Smoke load.** The evaluator's own preflight loaded each file, checked its
  digest and ran one made-up sentence through the frozen prompt and the
  log-probability recorder. No VAERS text was used and nothing was scored.
* **For the freeze (19.9):** each LLM arm is
  `{"status": "pinned", "gguf_sha256": <the digest above>}`, and `label_gate` holds
  the sheet, ids and verdicts digests and the counts of `audit_round1.json`.

### 19.18 The E arm's code (25 December 2026, before any arm is scored)

Code in `e1/encoder_arm.py` (everything that needs no model) and `e1/encoder_torch.py` (the
only file that imports torch). No bar, criterion, model, budget or hyperparameter of 19.13
changes. No E run has started, and nothing has been scored.

**Running it.** `probe` (speed, memory and bit-exact resumption on random token ids),
`train`, `tag`, `select`, `collect`. `train` has no option for steps, batch, checkpoints or
threads; seeds 1 and 2 take their rate from the seed-0 selection, not from an argument.
`train`, `tag` and `select` read `reports.jsonl` by its pinned digest and name one split,
train or dev. A test row is dropped as soon as its split is seen. Only the evaluator reads
test.

**Chunks (not in 19.13).** A cloud background command has a time limit, so a run can stop
after `--max-minutes`, save its weights and optimiser state, and continue with the same
command. Batches are redrawn from the seed, so the continued run trains on the same batches;
`probe` checks on the real libraries that a continued run gives the same weights as an
unbroken one, and no run is started if it does not. The number of continuations is
recorded. A continuation on another machine or with other versions is refused, and so is tagging there.

**Choices 19.13 left open.**

- Whitespace is ASCII whitespace. The tokenizer is read with the `tokenizers` library from
  `tokenizer.json`, with truncation and padding off.
- The neg mask is computed on the whole narrative, as arm A's is; tokens exist only for the
  shown text. A pos row is pooled only if its label ends inside the shown text.
- The "3 from all pooled rows" are uniform over the pos, neg and bg rows laid end to end.
  Draw order: pos, neg, any.
- Each checkpoint is the encoder, the head transform and the new layer as one safetensors
  file. The dev tags hold candidates per row and stay private.

**The evaluator.** E now has a runner, so a freeze may pin it. Its entry is
`{"status": "pinned", "seeds": {"0": {file, file_sha256, lr, checkpoint, tau}, "1": ..,
"2": ..}}`, which `collect` writes; `lr` must be one value across the seeds, and `file`
must be the name that carries that seed, rate and checkpoint. Each seed is an
arm (`E/s0`..`E/s2`); criterion 5 and the 19.8 sample (seed 0) already expect those names.
The preflight checks the encoder files and each checkpoint digest and runs a made-up
sentence and a made-up full-length multibyte input before the test split is claimed. Both new files are pinned by the freeze as
evaluator files. This replaces "no runner for E" in 19.16.

**Not settled here.**

- The evaluator needs torch to score a pinned E, and torch is approved for the cloud
  environment only. Where the single test run happens has to be decided before the freeze.
  **Decided on 26 December 2026 (19.20):** on the rented machine where E trains.
- The cloud VM offered has fewer cores than the 8 threads of 19.13. The setting is kept.
  **Superseded by 19.20:** the rented machine has 8 or more cores.
- The real backend refuses to load unless `HF_HUB_OFFLINE=1` and `TRANSFORMERS_OFFLINE=1`
  are set in the shell; the evaluator's shell needs them too.

### 19.19 Amendment: the label-audit convention is lenient, and the strict reading is reported beside it (26 December 2026)

The owner decided this on 26 December 2026. No arm has been scored on 2018 test. The
gate's bound (0.85), the sample, rater 1's verdicts, the evaluator and every arm are
unchanged.

**The convention (lenient).** A symptom given at an interval from vaccination counts as
stating its onset, unless the text shows that the interval times something else (a later
symptom, a call, a visit or a recovery). The **strict** reading requires onset wording;
the onset verbs of 4.2 step 5, such as "experienced", "noticed" and "woke", count as such
wording. The strict reading is reported beside the lenient one wherever the audit is
cited.

**Why lenient.**

* 4.2 step 5 accepts a span that is anchored to vaccination, with no onset verb.
* Builder rule R4 (`builder/onset.py`) keeps an anchored "after" phrase that has no other
  cue, as in "symptom N days after vaccination".
* The 2019 model was trained on labels built this way.
* The 2019 audit counts (round 2: 14 of 200 not clean; round 3: 4 of 100) only make sense
  under the lenient reading. **This is an inference**, not a recorded convention: about
  16% of the 2019 train labels have no onset verb of the builder's list in their sentence
  (673 of 4,235, searched within the builder's sentence bounds; 1,163, about 27%, with
  only the eight verbs written in 4.2 step 5), which is well above either round's
  not-clean share. A missing verb is only a proxy for a strict "partial". Those figures
  are for the final G2 label set, while round 2 sampled the set before G2 and round 3
  only labels that G2 had added or changed.

**The two ratings.** Rater 1 is the Claude worker of 19.17. Rater 2 is a separate Claude
instance that judged the same 200 items, under both readings, blind to rater 1's
verdicts. The sheet shows `NUMDAYS`, so neither rating is claimed to be blind to it.
Counts only:

| Rating | Clean / partial / wrong | Wilson 95% lower bound on clean | Gate (lower >= 0.85) |
|---|---|---:|---|
| Rater 1 (the gate of record) | 184 / 13 / 3 | 0.874 | **pass** |
| Rater 2, lenient | 181 / 16 / 3 | 0.856 | **pass**, by one item (it needs 180) |
| Rater 2, strict | 156 / 41 / 3 | 0.718 | **fail** |

| Agreement with rater 1 (clean / partial / wrong) | Same verdict | Cohen's kappa |
|---|---:|---:|
| Rater 2, lenient | 193 / 200 | 0.784 |
| Rater 2, strict | 170 / 200 | 0.442 |

Both raters marked the same 3 items wrong. Rater 2's verdicts are kept beside the sheet,
outside the repository (sha256
`513b7eea183f92bcb293b29d179b370655abf955ead1cf15e3bd6f487ef55527`). The evaluator's
label gate (19.16) still reads rater 1's verdicts file and the frozen counts, and nothing
of rater 2's.

**What this does and does not show.**

* The convention was written down **after** the audit counts had been seen.
* 4.4 does not settle the question on its own: it does not say whether an interval from
  vaccination, with no onset wording, states an onset.
* Both raters are Claude instances. This is a sample review, not human adjudication, and
  their agreement may reflect errors they share. The adjudication by a person in 19.8 is
  of the test run's wrong answers, not of this sample.
* **This audit does not support any claim, in a paper or elsewhere, that requires the
  labels to carry explicit onset wording.** Under that requirement it fails.
* The gate passes **only under the lenient convention**, and by 1 to 4 items: rater 2
  has one clean item to spare and rater 1 has four.

### 19.20 Amendment: where E trains and where the single test run happens (26 December 2026)

The owner decided this on 26 December 2026. No E run has started, no arm has been scored
on 2018 test, and no 2018 dev result of E exists. No bar, criterion, model, budget,
hyperparameter or line of code changes. It replaces "E's five training runs run in a
cloud CPU session" (the status of 25 December) and settles the first open point of 19.18.

**Decided.**

1. **Training.** E trains on an x86 Linux machine that the owner rents and controls: 8 or
   more cores, 32 GB of RAM, and disk for about 9 GB of checkpoints plus data. The owner
   picks and pays the provider. A Claude Code session runs on that machine. The owner
   copies every checkpoint to `~/src/medical-data/weights/` with `scp` (19.12).
2. **The single test run** (19.9) happens on that same kind of machine, all of it. The
   frozen evaluator, every arm's weights (JAX `.npz` for the A arms, the ModernBERT
   checkpoints for E, the Qwen3-8B and Phi-4-mini GGUFs for B1 and B2) and the 2018 data
   are moved there, so every arm is scored in one place under one freeze.
3. **Torch is never installed on the owner's Mac.**
4. VAERS zips are supplied by the owner (2.2, 19.11). Code never fetches them.
5. **Dependencies approved on the rented machine only:** the torch 2.12.0 CPU wheel,
   transformers 5.10.2, tokenizers, safetensors and, for the test run, the JAX stack and
   llama-cpp-python, with their hash-pinned dependencies and what builds them
   (scikit-build-core, pathspec; a compiler, CMake and Ninja from apt). Nothing is added
   to the repository's allowlist.

**Why.** The evaluator needs torch to score a pinned E (19.18), and torch is not to be
installed on the Mac. Running the test anywhere else would split the single read across
machines.

**What goes to the rented machine.** The 2018 zip (the reports file is built there), the
2019 reports file if A+2019-retrained is pinned, the cross-year exclusion list (row ids),
the label-audit files (narrative excerpts) and weights learned from VAERS narratives go to
a third party's hardware for the length of the work. The data
is public and de-identified. None of it is committed or published, and the machine is
wiped afterwards.

**Cost is reported per hardware** (19.6, 19.13). Every time, memory and money figure
names the machine it was measured on, and figures from different machines are not
compared as if from one:

| Figure | Machine |
|---|---|
| A+frozen training (2019) | the Linux x86 container of 18.5 |
| A+2018 training and dev selection | the rented machine (19.21) |
| E training, tagging and dev selection | the rented machine |
| Inference CPU seconds and process RSS of every arm in the test run | the rented machine |

For the rented machine the record states the provider, instance type, CPU model, cores,
RAM, operating system, hours and price.

**An arm trained on one CPU architecture and scored on another** (open when this section was
written; **settled in 19.21**, and kept here as the reason). This concerns any
A-arm weights trained on the M2 Max (arm64) and scored on x86. That is the plan for the
three A+2018 seeds. No A+2018 checkpoint or dev result was in this branch or on the Mac
when this was written. A+frozen was trained on x86 (18.5).

* **It can change a result.** The weights load bit for bit, and the freeze's parameter
  digest passes on any machine, so the digests do not show the difference. JAX on CPU
  compiles float32 arithmetic for the processor it runs on (vector width, fused
  multiply-add, order of reductions, approximations of `exp` and `erf`), so byte scores
  can differ in their last digits between arm64 and x86. 6.6 already expects
  bit-exactness only on the same CPU and JAX version. The grammar, the date reader and
  the clash rule are integer and string code, so a decision changes only if a candidate's
  highest candidate score (kept to six places) lies within that difference of the frozen
  threshold tau, or two candidates' scores lie within it of each other, because the highest
  one is cited (15.3). Nobody has measured how often that happens here. The replay check
  of our arms (6.2, 19.7 criterion 1) re-runs the decision on the recorded scores on one
  machine, so it cannot detect it.
* **The JAX version differs too.** The 2019 runs and the Mac use jax 0.12.1 and numpy
  2.5.5, which need Python 3.12 or later. Arm E's code requires Python 3.10 and numpy
  2.2.6 (19.13), and the evaluator runs every arm in one interpreter. The newest JAX for
  Python 3.10 is 0.6.2. So, as the code stands, the test run would score the A arms with
  another JAX version than the one that trained and selected them.
* **Proposed, not adopted.**
  (a) *Parity check before the freeze:* on both machines, run each A checkpoint that the
  freeze will pin over 2018 dev (no test row) at its frozen setting, and compare the
  decisions row by row and the largest difference in candidate score. The rule for a
  mismatch is written down before the check is run. One candidate: the rented machine's
  decisions are the ones of record, each selection is re-run there before the freeze, and
  the number of differing dev rows is reported beside the results.
  (b) *Train and select A+2018 on the rented machine,* which removes the difference for
  A+2018 but not for A+frozen's JAX version.
  (c) *One Python 3.12 environment for everything:* change arm E's version pins
  (19.13, `encoder_torch.py`) to Python 3.12 before E trains, keeping jax 0.12.1. This is
  a code change and needs its own dated amendment. It does not remove the arm64 to x86
  difference.

**Left for the owner to decide** (all decided on 26 December 2026, 19.21):

1. whether to run a parity check, and the rule for a mismatch;
2. which machine trains A+2018;
3. which Python and JAX the rented machine uses;
4. where the private files of the test run go. The adjudication of 19.8 needs the sheet,
   the key and the verdicts file written during the run. The sheet holds narrative text.
   Wiping the machine before they are copied to the owner's private directory would make
   19.8 impossible.

**Also not covered by any code yet:** the per-arm peak RSS of 19.6 and 19.16, and the
extraction probe for E of 19.12. Both need torch for E, so they need a rented machine.
The probe must be run before any weights are published, not before the test run.

### 19.21 Amendment: one x86 machine and one Python 3.12 environment for every arm; the adjudication files (26 December 2026)

The owner decided these on 26 December 2026, before the freeze. No E run and no A+2018 run
on 2018 had started, no 2018 dev result of either existed, and no arm had been scored on
2018 test. No bar, criterion, model, budget, hyperparameter, seed or selection rule changes.
They settle the four points that 19.20 left to the owner.

**1. A+2018 is trained and selected on the rented machine too**, the x86 Linux machine of
19.20. A+frozen was trained on x86 (18.5). So every arm is trained and scored on one CPU
architecture, and A+2018 and E on one machine. This is 19.20's proposal (b).

* **No parity check is run** (19.20's proposal (a)), because no arm crosses architectures.
  What remains: A+frozen's 2019 container and the rented machine are different x86 CPUs, and
  6.6 expects bit-exactness only on the same CPU and JAX version. That is not measured. The
  weights and digests are unchanged by it; a byte score could differ in its last digits.
* **Training and selection use the existing programs and flags.** `extractor/train.py`
  (12.1; `--neg-mask` for v2) for seeds 0, 1 and 2, then `extractor/evaluate.py cands
  --split dev` for each of a seed's six checkpoints and `extractor/evaluate.py plus`, the
  16.3 rule over 48 settings (19.15). None of these files changes.
* **The A+2018 files have their own names.** `train.py` calls a checkpoint
  `adj107[v2]_s<seed>.step<N>.npz`, whatever the data, so A+frozen and A+2018 seed 0 would
  share a name in the evaluator's one weights folder. `e1/aplus2018.py train` runs the
  pinned `train.py` into a staging folder and moves each checkpoint to
  `aplus2018-adj107[v2]_s<seed>.step<N>.npz`. The freeze check (`e1/e1_freeze.py`) now
  refuses an A+2018 entry whose file name does not match its variant, seed and step.
* `e1/aplus2018.py collect` checks, for all three seeds, that the training records, the
  weights files and the dev candidate logs agree and that each selection report covers the 48
  settings, and writes the freeze's `A+2018` entry, so no digest is copied by hand. It does not
  recompute a selection; the run procedure reruns `plus`, which is deterministic, every time,
  so each selection comes from that seed's candidates. It computes no result.

**2. Arm E moves to Python 3.12, and one interpreter runs every arm** (19.20's proposal (c)).
These replace the Python and numpy versions of 19.13:

| | Version |
|---|---|
| Python | 3.12 (3.12.3 on Ubuntu 24.04; the Mac venv of 19.17 has 3.12.7) |
| jax, jaxlib | **0.12.1** |
| optax | 0.2.9 |
| numpy | 2.5.5 |
| torch (CPU), transformers | 2.12.0, 5.10.2, as before |
| tokenizers, safetensors | 0.22.2, 0.7.0, as before |

JAX 0.12.1 is the version that trained and selected A+frozen (13.1, 18), and jax, optax and
numpy are the Mac venv's versions. `e1/encoder_torch.py` now requires Python 3.12 and numpy
2.5.5; `e1/aplus2018.py` requires Python 3.12 and these jax, jaxlib, optax and numpy
versions. The evaluator itself does not check the JAX version: the test-run procedure checks
it before the run. Every pinned version has a published CPython 3.12 Linux x86_64 wheel (or
a pure-Python wheel), checked on 26 December 2026 with `pip install --dry-run
--only-binary=:all:`; llama-cpp-python 0.3.16 is built from its sdist, as in 19.17. No
library was installed on the rented machine or the Mac for that check, and E's real backend
has not yet run under 3.12: its probe (19.18) is the first thing that does.

**3. The adjudication files.** After the single test read, the adjudication sheet, its key
and the verdicts file are copied with `scp` to `~/src/medical-data/e1-2018/` on the owner's
Mac, and their sha256 compared with the machine's (and, for the sheet and key, with those in
`test_e1.json`). **They are never committed.** VAERS is public and de-identified. Only then,
and after the committed records and the checkpoints are safe, is the machine wiped. The
per-row decisions and candidates are not copied and are wiped with it.
(**The per-row test decisions are now copied home too**: 19.22.)

**4. Build dependencies, on the rented machine only.** Approved: `scikit-build-core` and
`pathspec` (pip, pinned by hash), and the system compiler, CMake and Ninja (apt), to build
llama-cpp-python. Nothing is added to the repository's allowlist or installed on the Mac.

### 19.22 Amendment: the read-once tag, a durable claim, and what is copied home (26 December 2026)

Made before the freeze, with no arm scored on 2018 test. No bar, criterion, arm, model,
budget or selection rule changes.

**1. The per-row test decisions are copied home (owner, 26 December 2026).** This replaces the
last sentence of 19.21 item 3 as far as the test run's decisions go. After the single read,
every arm's `decisions.<arm>.jsonl` (and the LLM arms' `.replay.jsonl`) is copied with `scp`
to `~/src/medical-data/e1-2018/` on the owner's Mac, with the adjudication sheet, key and
verdicts, and each file's sha256 is compared with the machine's. Only then is the machine
wiped. These files hold row ids and can quote narrative text: they stay private and are
**never committed**. They also say which arm gave which answer, so no rater opens them before
every verdict is in. The dev candidates and dev decisions are still not copied.

**2. The read-once tag.** The ledger and `results/2018/test_read.json` (19.9) stay on the run
machine until they are committed and pushed, so nothing tells a second machine that a run has
started. Therefore, before the run:

1. `git ls-remote --tags origin e1-test-run-started` must succeed and print nothing. If it
   finds the tag, stop. A command that fails is not an answer: stop too.
2. The owner pushes a lightweight tag at the freeze commit,
   `git push origin <freeze commit>:refs/tags/e1-test-run-started`, and git must report a
   new tag (not "Everything up-to-date"). No session creates or pushes it.
3. The session waits for the owner's confirmation and checks that origin shows the tag at
   the freeze commit.

The tag means "a run was started", not "the read was used". A refusal before the claim leaves
the read unused; only the same machine, showing that it has neither record, may then continue
with the same tag, on the owner's word. A machine that does not hold the first attempt's state
and finds the tag stops. The tag is never deleted after a claim. It is part of the run
procedure; `e1_run.py` does not check it, so it stops mistakes, not someone who skips it.

**Why the name is safe.** A push of a tag runs the workflows of the tagged commit. On 26
December 2026, over every file in `.github/workflows/` at `99f96538e13` and at
`origin/main` (`773550d9f07`): the only `on.push.tags` patterns are
`bookmarks-extension-v*`, `hello-world-extension-v*`, `twig-vscode-v*`, `venture-v*` and
`visicalc-v*`, none of which matches `e1-test-run-started`; every other `push` trigger is
limited by `branches`, so a tag does not start it; and no workflow triggers on `create` or
`delete`. So the tag starts no CI, release or publish job, and it does not move the branch
tip. The repository's one ruleset (`BlockMainPush`) targets branches, not tags. If the freeze
commit's `.github/workflows/` differs from `99f96538e13`'s, repeat this check before the push.

**3. The claim is durable.** `e1/e1_run.py` now fsyncs each record's directory (and the
ledger directory's parent, since the ledger directory may be new), not only the file, before
any test row is read. If that fails, it stops and the read counts as used.

**4. Before the wipe.** The session lists what will be removed and waits for the owner to
reply `wipe`. Destroying the instance stays the last step.

**5. Logs are private.** `run.log`, `probe.err`, `aplus2018-run.log` and `test-run.log` can
quote narrative text in a traceback or a warning. They may be copied home with the records;
they are never committed (and `*.log` and `*.err` are ignored here).
