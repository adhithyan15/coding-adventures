# ADJ109 — Is this report serious? Cited facts, a regulatory rulebook, all on CPU

Status: **phase 0 (this spec).** No code, labels or runs yet. The 2019 counts in section 3
were computed locally; only the counts are recorded.

## 1. Why this experiment

The owner needs working results, at scale, that **need no clinician to score**. ADJ108
(Brighton anaphylaxis) is the stronger clinical showcase, but it needs clinician gold and
has a few hundred reports a year. This experiment uses the same architecture on a question
whose answer every VAERS report already carries in structured fields, at about 50,000
reports a year.

**The question is the regulatory one:** is the adverse event *serious*, and by which
criterion? US regulation defines a serious adverse experience by a closed list of
outcomes:

* death;
* life-threatening;
* inpatient hospitalisation or prolonged hospitalisation;
* persistent or significant disability or incapacity;
* a congenital anomaly or birth defect;
* an important medical event judged to need intervention to prevent one of these.

Seriousness decides reporting timelines, so pharmacovigilance staff make this call on every
case. VAERS reports record five of these outcomes as structured flags, plus prolonged
hospitalisation. Those flags are the machine-checkable answer.

```
narrative (messy, human-written)
    │  extractor: small CPU model, byte provenance, typed abstention          (neural, recorded)
    ▼
facts: outcome mentions with span, polarity, subject, timing
    │  verifier gate: byte check, closed vocabulary                          (deterministic)
    ▼
rulebook: the seriousness definition + the attribution rules                 (deterministic, CPU)
    │
    ▼
serious / not serious / insufficient evidence + the criteria met + a derivation tree
```

### 1.1 Why the reasoning layer matters here

A keyword search for "hospital" or "died" is a strong baseline. It is wrong in exactly the
ways the rulebook is built to handle, and each of these is a rule over extracted facts:

| Pattern in the narrative | Keyword says | Rule |
|---|---|---|
| "was **not** admitted", "no hospitalisation" | serious | polarity: negated facts never meet a criterion |
| "her **mother** died last year" | serious | subject: only the patient's outcomes count |
| "hospitalised in 2015 for asthma" (history) | serious | timing: an outcome before vaccination is not an outcome of the event |
| "seen in the ER and discharged" | serious | an ER visit or observation is not inpatient admission |
| "may need to be admitted" | serious | uncertain facts are shown in the tree but never meet a criterion |

The experiment measures how much each rule buys (8, the ablation). That is the evidence
that reasoning over facts beats reading for keywords.

### 1.2 The question

Can a small, provenance-aware CPU extractor plus a deterministic rulebook decide
seriousness and the criteria met, cite the bytes for every criterion, and abstain when the
narrative does not say? How does it compare with local LLMs asked directly, with LLMs
feeding our rulebook, and with keyword search? What does it cost to run over a whole year
of reports on a CPU?

### 1.3 What this experiment does not claim

* The structured flags are what the **reporter** ticked. They are not adjudicated truth.
  Like ADJ107's `NUMDAYS`, they are an imperfect oracle. Disagreements are sampled and read
  (6.4), and the share that are label errors is reported.
* **No causality, safety or incidence claim.** Serious does not mean caused by a vaccine.
* **The "important medical event" criterion is a clinical judgement with no flag.** It is
  out of scope. Section 11 says where clinicians come in.

## 2. Data, terms and privacy

The ADJ107 rules apply unchanged:

* the owner downloads each VAERS zip by hand;
* every input is pinned by sha256 (2019: `76a3690e...`);
* the privacy and commit policy (ADJ107 2.4) holds: no narratives, `VAERS_ID`s,
  per-report labels or per-report predictions are committed, and results are counts, rates,
  intervals and digests;
* host services stay behind injected capabilities (ADJ107 2.5).

**No MedDRA.** The outcome flags are not MedDRA terms. Nothing here uses coded symptom
terms, so ADJ108's MedDRA gate does not apply.

## 3. Feasibility (2019; computed locally, counts only)

50,742 report rows in `2019VAERSDATA.csv`.

| Flag | Reports with Y |
|---|---:|
| Died | 198 |
| Life-threatening | 343 |
| Hospitalised | 2,063 |
| Prolonged hospitalisation | 40 |
| Disability | 1,115 |
| Birth defect | 28 |
| **Any of the six (serious)** | **3,196** |
| ER visit (old and new field) | 582 / 4,458 |
| Office visit | 12,484 |

* **Narrative evidence, by a crude local regex.**
  * The narrative mentions admission or hospitalisation in 1,395 of 2,063 hospitalised
    reports. It also mentions it in 252 reports not flagged as hospitalised: history,
    negations and other people. This is the 1.1 problem, measured.
  * Death is mentioned in 157 of 198 died reports. Death words appear in 1,880 reports in
    all: history, "fear of death", other people.
* **ER visits (about 5,000) are the hard negatives.** They are not serious by themselves.
* **Scale.** One year gives about 3,200 serious and 47,500 non-serious reports. Each added
  year (2020-2023, owner-supplied) adds 50,000 to more than 700,000 reports.

## 4. Splits

ADJ107's 2019 group split is reused unchanged (ADJ107 5.1-5.2): train, dev and test,
grouped so near-duplicate narratives never straddle a split. Joining on the same report
rows keeps ADJ107's test reports as ADJ109 test reports, so no ADJ107 training text leaks
into ADJ109 test.

**Year hold-out.** Once the owner supplies 2020, its reports are a second test set, run
once after the freeze. That year's reports are not seen in development.

## 5. Facts and the rulebook

### 5.1 The fact vocabulary (closed)

A fact is `(kind, polarity, subject, timing, span)`.

| Field | Values |
|---|---|
| `kind` | `death`, `life_threatening`, `hospitalised`, `hospital_prolonged`, `disability`, `congenital_anomaly`, and three non-criteria kinds the rules must see so they can reject them: `er_visit`, `observation`, `office_visit` |
| `polarity` | `affirmed`, `negated`, `uncertain` |
| `subject` | `patient`, `other` (a relative, another patient), `unknown` |
| `timing` | `after_vaccination`, `before_vaccination` (history), `unknown` |
| `span` | the byte range of the mention |

* **The kind** comes from the extractor's tag.
* **Polarity, subject and timing** come from deterministic cue rules over the sentence
  around the span:
  * a NegEx-style negation and uncertainty window;
  * subject cues (kin words, "another patient");
  * timing cues ("history of", a year before the vaccination date, "previously");
  * ADJ107's date reader, where a date is stated.

  The cue rules are code, mined and checked on train only.

### 5.2 The rules

Criterion `c` is **met** if some fact has `kind = c`, `polarity = affirmed`,
`subject = patient` and `timing != before_vaccination`. The output is then:

| Condition | Output |
|---|---|
| at least one criterion met | **serious**, plus the criteria met, each with its spans |
| no criterion met, and the narrative affirms only non-criteria outcomes (ER, observation, office) or none, with no uncertain or unknown-subject criterion fact | **not serious** |
| no criterion met, but an `uncertain` or `subject = unknown` criterion fact exists | **insufficient evidence** (typed abstention) |

The derivation tree lists:

* every criterion;
* the facts that met it, each with its span;
* the facts rejected, and which rule rejected them (negated, other subject, history,
  non-criterion kind, uncertain).

A rejected fact is shown, not dropped. That is what makes a "not serious" defensible.

### 5.3 Two implementations

As in ADJ108 5.4, the rules are written twice: in Adj-Lang (`rulebook/seriousness.adj`,
run by `adj-lang` and `logic-engine` on CPU) and as a Python reference. A test enumerates
every combination of fact fields up to three facts per report and requires both to give
the same output, criteria and rejection reasons. A negative control (one rule deliberately
broken) must fail it.

## 6. Labels

### 6.1 Report-level labels (every report)

The six flags give, for every report, the criteria the reporter ticked. Serious means any
flag is ticked. The flags are recorded locally per report and never committed.

### 6.2 Verified spans (training)

* **A span label** is a lexicon match for kind `c` in a report whose flag for `c` is Y,
  where the cue rules give `affirmed / patient / not before`. This mirrors ADJ107 4.2: two
  independent records agree.
* **Negative spans** are lexicon matches for `c` in reports whose flag for `c` is N. They
  teach the extractor what a history, negated or other-subject mention looks like. They are
  labelled with the cue rules' attributes, never with `c` met.
* **Training data** comes only from the train split, from real narratives and
  deterministic code. Claude writes no training text or labels.

### 6.3 Answerable reports (the owner's bar)

A report is **answerable for c** when its narrative, in the shown 2,000-byte cut, contains
a verified span for `c` (6.2). The owner's bar (ADJ107 15.1) applies per criterion and
overall: on answerable reports, at most 2% abstention and at most 2% wrong.

### 6.4 The imperfect oracle

For each arm on dev, and once on test, a seeded sample of disagreements with the flags is
read: up to 50 per arm. Each is categorised as:

* oracle (the flag is wrong);
* reader (the extractor misread);
* rule (the rulebook decided wrongly on correct facts);
* not stated (the narrative does not say).

This is ADJ107 6.7 extended with a rule category, which the derivation tree makes
mechanical.

## 7. Arms

| Arm | Facts from | Decision from |
|---|---|---|
| **A** | small CPU extractor (ADJ107 arm-A architecture, kinds as tags) + cue rules + gate | rulebook |
| A0 | lexicon + cue rules + gate | rulebook |
| K | keyword search: any criterion word anywhere means serious, with that criterion | none (no attributes, no rules) |
| B-direct (Qwen3-8B, Phi-4-mini) | n/a | the LLM, asked for seriousness, the criteria and a quote per criterion |
| B-facts (same LLMs) | the LLM extracts facts as JSON (closed vocabulary with attributes, quotes) + gate | rulebook |
| M | n/a | always "not serious" (the majority) |

**The ablation** (A, A0): drop one rule at a time (negation, subject, timing, the
non-criteria kinds) and report the change in PPV and sensitivity. That measures 1.1.

**LLM arms** run on a seeded dev sample (400) plus every answerable dev report, then the
same design on test. This follows ADJ107 18, because a whole year at 7-25 seconds per
report is weeks of CPU. The cost of running the LLMs over a whole year is extrapolated and
reported as such.

## 8. Metrics

* **Serious against flags.** Sensitivity, PPV, F1 and specificity with Wilson intervals,
  on all dev and test reports for A, A0, K and M. For the LLMs, on the 400 plus the
  answerable reports.
* **Per criterion.** The same metrics for each of the six flags.
* **Owner's bar.** On answerable reports, per criterion and overall.
* **Defensibility.**
  * The share of criteria met whose spans pass the byte check.
  * The share of LLM quotes that are verbatim.
  * Rulebook replay identity.
  * LLM replay identity.
* **Ablation.** As in section 7.
* **Scale and cost.** Wall time and peak memory to process every 2019 report on stated
  cores, for A, A0 and K, measured end to end. For the LLMs, extrapolated from the sample.

## 9. Freeze and the single test run

ADJ107 6.5 discipline applies:

* the following are frozen at one commit: the lexicon, cue rules, rulebook (both
  implementations), extractor weights (by digest), thresholds, LLM prompts and decoding;
* test runs once;
* the results are reported, including failures;
* nothing is tuned afterwards.

The 2020 hold-out, if supplied, runs once after the same freeze.

## 10. Phases

| Phase | Content |
|---|---|
| 0 | this spec |
| 1 | builder: join flags to ADJ107's report rows; lexicon mining on train; cue rules; verified and negative spans; precision audit of a sample of verified spans (gate: at least 95%, as ADJ107 4.4); A0 and K on dev; rulebook in Python and Adj-Lang with the equivalence test |
| 2 | extractor training on CPU; arm A on dev; LLM arms on dev; ablation; disagreement reading |
| 3 | freeze, single test run, write-up |
| 4 | 2020 year hold-out (owner-supplied zip); whole-year cost measurement |

## 11. Where clinicians come in (after results)

Seriousness has two parts clinicians would own:

* auditing a sample of the derivation trees ("is this rejection right?");
* the "important medical event" criterion, which no flag records and which needs medical
  judgement.

ADJ108's Brighton grading is the deeper clinical task. ADJ109's results are what to show
first.

## 12. Expectations (stated before phase 1)

* **K** has sensitivity of about 75% with PPV well below 70%, because history, negations
  and other people trigger it.
* **A0 and A** raise PPV by at least 15 points over K at a sensitivity cost of under 5
  points. Most of the gain comes from timing (history) and the non-criteria kinds (ER).
* **On answerable reports**, A meets the owner's bar for hospitalisation and death. The
  rarer criteria (disability, congenital anomaly) have too few reports for a tight bound,
  and their intervals are reported.
* **B-direct** has sensitivity near A's but more false positives on history. B-facts beats
  B-direct with the same model.
* **A processes all of 2019 in under an hour on one core.** Qwen would need weeks.
* **Disagreement reading** finds at least 20% of K's and the LLMs' disagreements are
  oracle errors (flags not ticked when the narrative clearly says so).

Failure on any of these is reported, not hidden.

## 13. Phase 1 results (dev, 2019; Python rulebook, A0 and K)

Phase 1 is split in two. **1a** (this section) covers the builder, the lexicon, the cue
rules, the Python rulebook, the precision audits, A0 and K on dev, and the whole-year
scale run. **1b** covers the Adj-Lang rulebook and the 5.3 equivalence test, and follows
in its own PR. Counts are in `results/2019/dev_arms_p1.json` and
`results/2019/scale_a0.json`.

### 13.1 Inputs and a change from section 2

The 2019 zip was no longer on disk, so phase 1 pins what it reads instead
(`data/MANIFEST.json`):

* the extracted `2019VAERSDATA.csv` (sha256 `7278c62c...`, 45,917,834 bytes);
* ADJ107's `reports.jsonl` (sha256 `87468ea0...`, equal to ADJ107's committed
  `train_meta`).

Section 2's zip digest still names the source. `builder/build.py` joins the flags to
ADJ107's rows by `VAERS_ID#ORDER`. Dev has 5,209 reports, 391 of them serious (train
40,429 / 2,502; test 5,104 / 303).

### 13.2 Serious against the flags, all 5,209 dev reports

| Arm | TP | FP | FN | Abstain (pos / neg) | Sensitivity [95% CI] | PPV [95% CI] | F1 | Specificity |
|---|---:|---:|---:|---:|---|---|---:|---:|
| K (keywords) | 228 | 54 | 163 | 0 / 0 | 0.583 [0.534, 0.631] | 0.809 [0.759, 0.850] | 0.678 | 0.9888 |
| **A0** (lexicon + cues + rulebook) | 221 | 20 | 167 | 3 / 1 | 0.565 [0.516, 0.614] | **0.917** [0.875, 0.946] | **0.699** | **0.9956** |
| M (always not serious) | 0 | 0 | 391 | 0 / 0 | 0 | n/a | 0 | 1 |

* **The rules remove 63% of K's false positives** (54 to 20), at a cost of 7 true positives
  (1.8 points of sensitivity).
* **Death** shows the 1.1 problem most clearly. Death words without a ticked death flag
  are mostly history, fear and other people. K: 19 TP, 60 FP, PPV 0.24. A0: 18 TP, 6 FP,
  PPV 0.75.
* **Congenital anomaly.** K: 30 FP from pregnancy-registry boilerplate ("no birth defects")
  against one true report. A0: 1 FP, and it misses the true one.
* **Hospitalised.** PPV 0.910 under K, 0.952 under A0 (FP 20 to 10). Sensitivity is 0.698
  under K and 0.687 under A0.
* **Narratives rarely state the rarer criteria.** Disability is found in 9 of 98 reports
  with the flag, and life-threatening in 2 of 36. The flag carries information the
  narrative does not. That caps any narrative-only reader, LLMs included.

### 13.3 Ablation (A0, one gate off at a time)

| Gate removed | FP | PPV | Change in PPV |
|---|---:|---:|---:|
| none (A0) | 20 | 0.917 | |
| negation | 37 | 0.857 | -6.0 |
| timing (history) | 23 | 0.907 | -1.1 |
| setting (ER, observation) | 22 | 0.910 | -0.8 |
| uncertainty | 21 | 0.914 | -0.3 |
| subject | 20 | 0.917 | 0 |
| all five | 54 | 0.809 | -10.8 (equal to K) |

The gates interact: the single drops add to 8.1 points, against 10.8 for all five at once.
Across dev, the gates rejected these criterion facts (positive / negative reports):

| Gate | Positive reports | Negative reports |
|---|---:|---:|
| negation | 26 | 137 |
| uncertainty | 60 | 3 |
| timing | 2 | 4 |
| subject | 2 | 3 |
| setting | 0 | 2 |

### 13.4 The owner's bar

All 219 answerable dev reports are right under A0 and under K. There are no abstentions and
no wrong answers: the wrong-rate upper bound is 1.7% overall and 1.9% for hospitalisation.
This holds **by construction**: answerable means A0 found a fact that passes every gate,
and the flag is ticked (`evaluate.py` docstring). It becomes a test only for arm A and the
LLM arms (phase 2).

### 13.5 Precision audit of verified spans (train; gate 95%, section 10)

Two seeded samples of 60 verified train spans were read by Claude, in the role 6.4 gives
the reader.

| Audit | When | Result |
|---|---|---|
| 1 (seed 109) | before the fixes below | about 54/60: fails the gate |
| 2 (seed 110) | after the fixes | 60/60 if outcomes alleged in legal-claim lists count; 49/60 if they do not |

* **Fixes made on train after audit 1:**
  * the negation window widened to 8 tokens;
  * "history" and "pre-existing" added as history cues (pregnancy boilerplate);
  * bare "paralysed" dropped from disability (mostly transient on train);
  * simile cues added ("felt like dying");
  * "considered" removed from the uncertainty cues ("reporter considered it
    life-threatening" is an assertion).
* **Legal-claim lists.** These are lists of the form "including but not limited to death,
  disability...". Seriousness is assessed as reported, and the reporter ticked the flags.
  So the rule keeps such mentions affirmed and records a `claim` cue on the fact.
* **This decision was made after reading audit 2. Under the stricter reading the gate
  fails (82%).**
* **Phase 2 will train only on verified spans without the `claim` cue.** That sample was
  49/49, and the extractor needs no claim spans: the cue rules see the claim either way.

### 13.6 Scale, replay and the byte check (all 50,742 reports of 2019, one core)

| Measure | A0 |
|---|---|
| Wall time | 10.44 s (0.206 ms per report, 4,859 reports/s) |
| Peak RSS | 212.5 MB |
| Outputs | 1,643 serious, 49,060 not serious, 39 insufficient evidence |
| Rulebook replay | two passes byte-identical (decisions sha256 `3bf69c37...`) |
| Cited spans that pass the byte check | 3,079 of 3,079 |

The byte check re-reads each cited byte range of the shown cut and requires it to be a
lexicon mention of the criterion it is cited for. In ADJ107's runs, Qwen3-8B
took 16-25 s per report on 3 cores: 9-15 days of wall time for the same year.

### 13.7 Against the expectations (section 12)

| Expectation | Result |
|---|---|
| K sensitivity about 75% with PPV well below 70% | **missed both ways**: 0.583 and 0.809. The narratives state fewer criteria than the crude section-3 regex suggested, and what they state is more often true |
| A0 raises PPV by at least 15 points | **missed**: +10.8 |
| A0 costs under 5 points of sensitivity | **met**: -1.8 |
| Most of the gain comes from timing and the non-criteria kinds | **wrong**: negation gives most of it (6.0 points); timing gives 1.1; the non-criteria kinds give none beyond K |
| All of 2019 in under an hour on one core | **met** for A0: 10.4 s |

### 13.8 Disclosures

* **Dev was looked at during development.** Dev numbers were read once mid-phase. After
  that, one cue fix landed: pseudo-negation ("not limited to", "not only" are not
  negations). It came from a failing unit test, not from dev rows. On dev it turned one
  positive abstention into a true positive (TP 220 to 221, FP unchanged). Dev is still a
  development set; the test split is untouched.
* **Other choices fixed on train.** All lexicon and cue choices were made on train. The
  disability and claim decisions in 13.5 are post-hoc and stated as such.
* **What a sensitivity of 0.565 means.** It is measured against flags the narrative often
  does not support (13.2), so it is not a recall of stated facts. The phase-2 disagreement
  reading (6.4) splits the misses into oracle, reader, rule and not stated.

## 14. Phase 1b: the rulebook in Adj-Lang, and the equivalence test

### 14.1 What was built

* **`rulebook/seriousness.adj`** holds the section-5.2 rules as Adj-Lang Horn clauses,
  run on CPU by `adj-lang` and `logic-engine`.
  * A case supplies `fact(Case, Id, Kind, Polarity, Subject, Timing, Setting)` facts.
  * The rulebook derives `met`, `rejected` (the first failed gate), `serious`,
    `insufficient` and `not_serious`.
  * The gate order is written with negation as failure: a fact is rejected by G if it
    fails G and fails no earlier gate. The rules are stratified.
  * Every rule carries a `source` and a `trust` tier. Three cite the regulatory
    definition (21 CFR 600.80(a)), and the reading rules cite this README.
  * The ablation is `relate gate_off(G)`.
* **`adjrun/`** is a small Rust program (ADJ48's pattern). It reads a whole program on
  stdin, compiles it, enumerates every answer to each query, and prints the answers as
  sorted ground terms.
  * It fails closed: a compile error, or a search the engine reports as truncated, exits
    non-zero rather than print a partial answer set.
  * It has five Rust unit tests: serious, first-gate reasons, the ER admission, the
    uncertainty abstention with its ablation, and an empty case.
* **`rulebook/equivalence.py`** feeds both rulebooks the same cases. It requires the same
  output, the same set of (criterion, fact) pairs met, and the same set of (fact, gate)
  rejections.

### 14.2 Change from section 5.3

5.3 asked for every combination of up to three facts. There are 729 distinct facts
(9 kinds × 3⁴ attribute values), so all triples would be 64.8 million cases.

| Suite | Cases |
|---|---|
| Every fact under every one of the 32 gate subsets | 23,328 |
| Every unordered pair of facts | 266,085 |
| Seeded random triples, each under a random gate subset | 20,000 |

The decision is a union over facts of a per-fact gate outcome. So the single-fact suite
covers every rule under every ablation, and the pair suite covers every interaction of two
outcomes, such as one fact met while another abstains.

### 14.3 Results

`results/equivalence_p1b.json`: Adj-Lang rulebook sha256 `7c642c4b...`.

| Suite | Cases | Agree | Broken-rulebook control: mismatches caught |
|---|---:|---:|---:|
| Singles (every fact × 32 gate subsets) | 23,328 | 23,328 | 2,880 |
| Pairs (every unordered pair) | 266,085 | 266,085 | 49,932 |
| Triples (seeded) | 20,000 | 20,000 | 5,493 |
| **All** | **309,413** | **309,413** | **58,305** |

* **The two implementations agree on every case**: the output, the criteria met with
  their facts, and each rejected fact's gate.
* **The negative control fails as it must.** It flips one literal in the timing rule, and
  the comparison flags it on 58,305 cases. A harness that could not tell a broken rulebook
  from a correct one would prove nothing.
* **Cost.** The whole comparison took 48.5 minutes on one core (2,716 s user time):
  309,413 cases twice, at about 3 ms per case through the Adj-Lang engine in batches of
  10. Batches of 400 cost about 75 ms per case, because the SLD search scans every fact.
  That is fine for proof, and the Python rulebook is the one used at scale (13.6).
* **What this buys.** A reviewer can read the rules as Adj-Lang clauses, each with its
  citation, and know that the numbers in section 13 come from those rules. A disagreement
  between the readable rules and the code that produced the results would have shown up
  here.

## 15. Phase 2, pre-registered: arm A (written before training or any arm-A score)

### 15.1 The extractor and its labels

`extractor/ser_core.py` is ADJ107's tagger with a 13-label head (O, and B/I for each of
the six criteria). The encoder is unchanged: about 0.67 M parameters, W = 320-byte
windows, CPU, single-threaded XLA, float32.

**Training rows (train split only, over the 2,000-byte cut every arm reads):**

| Mention | Label |
|---|---|
| A verified span (6.2): a criterion mention in a report whose flag for it is Y, that passes every gate and carries no `claim` cue (13.5) | B/I of its criterion |
| A criterion mention in a report whose flag for it is N | O |
| Any other criterion mention: flag Y but a gate rejects it, or a claim-list mention | ignored in the loss, because its status is unknown |
| Non-criterion mentions, and every other byte | O |

**Counts on train.**

| Pool | Reports |
|---|---:|
| pos (at least one verified span) | 841 |
| neg (criterion mentions, no verified span) | 811 |
| bg (no criterion mention) | 38,777 |

There are 1,810 verified spans: hospitalised 1,183, death 429, disability 118,
life-threatening 72, congenital anomaly 7, prolonged hospitalisation 1. A further 452
spans are unknown and ignored.

**Training.** ADJ107's recipe and hyperparameters:

* 3,000 steps;
* batches of 16 pos-focus, 10 neg-focus and 6 mixed windows;
* entity weight 3;
* seed 0;
* checkpoints at 1,000, 2,000 and 3,000 steps.

Weights stay outside the repository. The meta record (`results/2019/train_meta.json`)
holds digests only.

### 15.2 Arm A and its selection on dev

* **Decoding.** Each window is decoded with a constrained Viterbi: I-c only after B-c or
  I-c. A span's score is its mean P(B-c or I-c).
* **Facts.** Spans scoring at least tau become facts of their criterion. The cue rules
  give them their attributes, exactly as for A0. The lexicon's non-criterion mentions are
  added as A0 has them. The rulebook (Python, proven equal to Adj-Lang in 14) decides.
* **The grid.** Three checkpoints × tau in {0.3, 0.5, 0.7, 0.9}: 12 cells.
* **Selection rule (fixed now).** The highest F1 for serious on dev wins. Ties go to the
  higher PPV, then the earlier checkpoint, then the higher tau. The selected cell is
  frozen with everything else before test (9).

### 15.3 What is reported

For every cell:

* serious against the flags, per criterion;
* the owner's bar on the answerable reports. A0 defines that set, so this is the first
  arm for which the bar is a real test;
* rejection counts.

Also reported:

* tagging cost (wall time per report on one core);
* replay: the logits digest of two tagging passes over dev.

### 15.4 Expectations (stated before training)

* **Arm A and A0 read the same lexicon-shaped evidence.** A learns which mentions the
  reporters also ticked, so it should raise PPV over A0 (0.917) at a small sensitivity
  cost. Expected: PPV ≥ 0.93, sensitivity within 3 points of A0's 0.565.
* **On the answerable reports**, A meets the owner's bar overall (abstain ≤ 2% and wrong
  ≤ 2%) and for hospitalisation. Death has too few reports (18) for a tight bound.
* **A cannot fix what the narratives do not say.** Sensitivity stays below 0.60 (13.2).
* **Cost.** Tagging the whole of 2019 takes under 30 minutes on one core.

### 15.5 The LLM arms, pre-registered (written and frozen before any model call)

**Models.** These are the same pinned local files as ADJ105-ADJ107: Qwen3-8B (Q4_K_M,
Apache-2.0) and Phi-4-mini-instruct (Q4_K_M, MIT). They run in llama.cpp on 3 cores.
Decoding is greedy, seed 109, under a JSON-schema grammar. Every arm reads the same
2,000-byte cut.

**Prompts.** `arms/prompts/{direct,facts}/` hold the prompts, frozen by sha256 in each
`FROZEN.json`; `llm_ser.py run` refuses any other bundle. Claude wrote the prompts: they
are instructions, not training text, and no model is trained on anything here.

| Arm | The model ... | Then ... |
|---|---|---|
| **B-direct** | decides `serious` (yes / no / insufficient_evidence) and quotes each criterion | nothing else |
| **B-facts** | lists outcome mentions as facts in our closed vocabulary (kind, polarity, subject, timing, setting, quote), and does not decide | our rulebook decides |

**The byte check.** A quote counts only if it occurs character for character in the
shown text (`score_llm.locate`).

* B-direct is scored twice:
  * **raw**: the model's answer as given;
  * **verified**: criteria without a verifiable quote are dropped, and a "yes" left with
    none becomes "not serious".
* B-facts drops every fact whose quote is not found.
* An unparseable completion counts as an abstention (B-direct) or as no facts (B-facts),
  with the reason recorded.

**Sample.** The rows are:

* a seeded 400 dev reports (`Random("adj109-llm-v1|dev")` over sorted report ids);
* plus every answerable dev report (219), giving at most 619 rows per model and variant.

Each part is used for different metrics:

* sensitivity, PPV, F1 and specificity are computed on the seeded 400 only, so the
  answerable rows do not skew them;
* the owner's bar is computed on all answerable reports;
* A0 and A are scored on the same 400, for a like-for-like comparison.

**Reported for each arm:**

* the metrics above, per criterion;
* the share of quotes or facts that pass the byte check;
* parse failures;
* wall seconds per report and the extrapolated cost of all of 2019.

**Replay.** Replay is checked on a fixed 20-row subset, re-run once per model and
variant.

**Expectations.**

* **B-direct (Qwen)** reaches sensitivity near A0's but lower PPV, because it calls ER
  visits and history serious more often.
* **B-facts beats B-direct with the same model** on PPV: the rules catch what the model's
  reasoning misses.
* **Phi-4-mini** is worse than Qwen on both variants.
* **On the answerable reports**, neither LLM arm meets the owner's bar. That was ADJ107's
  finding on a different task.
* **Cost.** Each LLM arm costs about 10^5 times A0 per report.

## 16. Phase 2 results: arm A on dev (2019)

Arm A is **worse than A0**: lower sensitivity and lower PPV, and it misses the owner's bar
on 22.8% of the answerable reports. Three of the four expectations in 15.4 failed. The
selection rule, the grid and the expectations were all fixed before training (15).

### 16.1 Training

* **3,000 steps**, seed 0, final loss 0.0043. The code hash at the end equals the hash at
  the start (`e073cd2e…`).
* **Time and memory:** 3,689 s of training, one core, peak RSS 1.55 GB.
* **One resume.** The container restarted shortly after step 200. Training resumed from
  its step-200 saved state (`resumed: 1` in the meta). That resume is bit-identical to an uninterrupted
  run (`test_train_resume_is_bit_identical`).
* **Windows:** pos 4,195, neg 5,248, bg 110,519. Spans: verified 1,810, unknown 452,
  lost 2. These match 15.1.

### 16.2 The 12 cells (serious against the flags, all 5,209 dev reports, 391 positive)

| Cell | TP | FP | FN | Sensitivity | PPV | F1 | Bar: wrong |
|---|---:|---:|---:|---:|---:|---:|---:|
| step1000 @ 0.3 | 264 | 404 | 125 | 0.675 | 0.395 | 0.499 | 5.0% |
| step1000 @ 0.5 | 261 | 374 | 129 | 0.668 | 0.411 | 0.509 | 5.0% |
| step1000 @ 0.7 | 210 | 190 | 180 | 0.537 | 0.525 | 0.531 | 20.6% |
| step1000 @ 0.9 | 152 | 66 | 238 | 0.389 | 0.697 | 0.499 | 36.2% |
| step2000 @ 0.3 | 210 | 74 | 179 | 0.537 | 0.739 | 0.622 | 18.4% |
| step2000 @ 0.5 | 210 | 69 | 179 | 0.537 | 0.753 | 0.627 | 18.4% |
| step2000 @ 0.7 | 191 | 41 | 200 | 0.489 | 0.823 | 0.613 | 24.7% |
| step2000 @ 0.9 | 158 | 15 | 232 | 0.404 | 0.913 | 0.560 | 36.1% |
| step3000 @ 0.3 | 206 | 52 | 185 | 0.527 | 0.798 | 0.635 | 20.5% |
| step3000 @ 0.5 | 206 | 51 | 185 | 0.527 | 0.802 | 0.636 | 20.5% |
| **step3000 @ 0.7 (selected)** | **201** | **40** | **190** | **0.514** | **0.834** | **0.636** | **22.8%** |
| step3000 @ 0.9 | 170 | 19 | 220 | 0.435 | 0.900 | 0.586 | 31.5% |
| *A0 (13.2), for reference* | *221* | *20* | *167* | *0.565* | *0.917* | *0.699* | *0% by construction* |

The rule picked **step3000 @ 0.7**:

* sensitivity 0.514 [0.465, 0.563];
* PPV 0.834 [0.782, 0.876];
* specificity 0.9917;
* no abstentions.

A0's PPV interval is [0.875, 0.946]. The two intervals barely overlap (0.875 to 0.876),
so arm A's lower PPV is very unlikely to be noise. Some cells reach a higher PPV (step2000 @ 0.9 reaches 0.913), but
always by giving up more sensitivity than A0.

**Per criterion, selected cell against A0 (TP / FP):**

| Criterion | Arm A | A0 |
|---|---|---|
| hospitalised | 168 / 20 (PPV 0.894) | 200 / 10 (PPV 0.952) |
| death | 13 / 18 (PPV 0.419) | 18 / 6 (PPV 0.750) |
| disability | 22 / 2 (PPV 0.917, sensitivity 0.22) | 9 / 7 (PPV 0.563, sensitivity 0.09) |
| life-threatening | 0 / 6 | 2 / 1 |

Disability is the one criterion where arm A beats A0, on both precision and recall.

### 16.3 The owner's bar (219 answerable reports)

Arm A gets 169 right and 50 wrong, with no abstentions. The wrong rate is 22.8%
[17.8%, 28.8%]. By criterion:

* hospitalised: 44 of 200 wrong (22.0%);
* death: 5 of 18 wrong;
* disability: 2 of 9 wrong;
* life-threatening: 2 of 2 wrong.

The bar is not met overall or for hospitalisation. Every answerable report has a criterion
mention that A0 found and the reporter confirmed, so these are reports where the full data
is in the narrative. Arm A does not abstain on them; it answers wrongly.

### 16.4 Why it fails (a diagnosis, made after the scores were read)

The diagnosis counts every miss on the answerable reports. It prints no text.

* **All 50 misses are recall failures of the tagger.** No span of the wanted criterion
  scored at least tau: in 45 there was no such span at all, and in 5 one scored below tau.
  No gate rejected a tagged span. 43 of the 50 are hospitalisation.
* **False positives double** (40 against 20). Most are death (16) and hospitalisation (17).
  A0's rules had already removed these for A0 (13.3).

The likely cause is the label design in 15.1. A criterion mention in a report whose flag is
N is labelled O, as if it were not a mention. Reporters often leave a box unticked even
when the narrative says "hospitalized". So the tagger is trained to predict something
noisy: whether the reporter ticked the box, given the surrounding 320 bytes. It learns that
by suppressing ordinary mentions (lost recall), not by learning which mentions count.
Telling apart mentions that count is the rulebook's job, and the rulebook already does it.

This is a hypothesis, not a result. Testing it needs a new pre-registered run: flag-N
mentions ignored in the loss instead of labelled O, so the tagger learns mention detection
only and the rules keep the decision. Because dev has now been seen, that run's dev
score is post hoc, and the held-out evidence is the single test run. Section 17
pre-registers it.

### 16.5 Against the expectations (15.4)

| Expectation | Result | |
|---|---|---|
| PPV ≥ 0.93, sensitivity within 3 points of 0.565 | PPV 0.834, sensitivity 0.514 (−5.1 points) | missed, both |
| Meets the bar overall and for hospitalisation | wrong 22.8% overall, 22.0% hospitalised | missed |
| Sensitivity stays below 0.60 | 0.514 | met |
| Tagging all of 2019 under 30 minutes, one core | 126–133 s per dev pass of 5,209 reports (24–26 ms each), about 21 minutes extrapolated | met, by extrapolation; the full-year pass was not run |

### 16.6 Replay

Dev was tagged twice with the step-3,000 weights. The two span files are byte-identical,
and all 5,209 logits digests match.

### 16.7 What this means for the headline comparison

The CPU arm to compare with the local LLMs is **A0**: lexicon, cue rules and the rulebook,
with every fact tied to a byte span. A learned tagger trained on these labels adds nothing
over A0 except on disability. Arm A stays in the frozen comparison as pre-registered, and
is reported next to A0 and the LLM arms on the same seeded 400 (15.5).

## 17. Phase 2c, pre-registered: retrain with flag-N mentions ignored (written before training 2c)

**The hypothesis (16.4).** Labelling a criterion mention O when the report's flag is N
teaches the tagger whether the box was ticked, which is noisy, not whether a mention is
there. That costs recall.

**The one change.** In `span_labels`, a criterion mention in a report whose flag is N
becomes **ignored in the loss** (like an unknown span), instead of O. Everything else is
exactly as in 15:

* the pools and the batch mix;
* seed 0 and 3,000 steps;
* the 12-cell grid and the selection rule;
* the cue rules and the rulebook.

The pool definitions do not change either. A report whose only criterion mentions are
flag-N is still "neg", and its windows still teach O on every other byte. A training
option selects the variant (`--flag-n ignore`); the default stays `O`, which is arm A. The
weights go to their own directory, and the meta to `results/2019/train_meta_2c.json`.

**Scored on dev, honestly labelled.** Dev has been read, so 2c is post hoc: the hypothesis
came from dev. Its numbers are reported as a dev result of a pre-registered follow-up, not
as a held-out result. The selected 2c cell is frozen next to arm A and A0 for the single
test run (9), and that run is the held-out evidence.

**Expectations (stated before training 2c).**

* **Recall comes back.** Sensitivity ≥ 0.55, against A's 0.514 and A0's 0.565. Fewer than
  25 of the 219 answerable reports have no span of the wanted kind; A had 50.
* **Precision comes from the rules, as for A0.** PPV ≥ 0.88, against A's 0.834 and A0's
  0.917.
* **F1:** above A's 0.636, and within 0.02 of A0's 0.699 either way. Beating A0 clearly is
  not expected: with the noise removed, the tagger mostly relearns the lexicon.
* **The owner's bar** stays out of reach, because any recall miss on an answerable report
  counts as wrong. Expected: wrong rate below 10%, but not ≤ 2%.
* **Disability:** A's gain over A0 survives (TP ≥ 15 with PPV ≥ 0.85).
* **Replay** is identical, and the tagging cost is unchanged.

If recall does not come back (sensitivity < 0.53), the hypothesis is wrong and 16.4 will
say so.

### 17.1 Results (dev; post hoc, as stated above)

* **Training:** 3,000 steps, final loss 0.0004, 3,295 s on one core, peak RSS 1.55 GB, no
  resume. The meta records `flag_n: ignore`. 2,514 spans are ignored in the loss, against
  452 for A; the extra 2,062 are the flag-N mentions. The 1,810 verified spans are unchanged.
* **Selected cell: step3000 @ 0.5.** On all 5,209 dev reports:

| Arm | TP | FP | FN | Sensitivity | PPV | F1 | Bar: wrong | Bar: abstain |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| A0 (13.2) | 221 | 20 | 167 | 0.565 | 0.917 | 0.699 | 0% (by construction) | 0% |
| A (16) | 201 | 40 | 190 | 0.514 | 0.834 | 0.636 | 22.8% | 0% |
| **2c** | **249** | **108** | **139** | **0.637** [0.588, 0.683] | **0.698** [0.648, 0.743] | **0.666** | **1.8%** (4 of 219) | **0.5%** (1 of 219) |

* **Per criterion (TP / FP):**
  * hospitalised 210 / 85;
  * death 17 / 21;
  * disability 26 / 4;
  * life-threatening 0 / 7.
* **The owner's bar is met** overall (wrong 1.8%, abstain 0.5%, both under 2%) and for
  hospitalisation (1 wrong of 200). It is not met for death (2 wrong of 18), disability
  (1 of 9) or life-threatening (1 wrong and 1 abstention of 2).
* **Replay:** two tagging passes over dev give byte-identical span files. The cost is
  unchanged: 118 to 142 s per dev pass.

**Against the expectations in 17:**

| Expectation | Result | |
|---|---|---|
| Recall comes back: sensitivity ≥ 0.55, fewer than 25 no-span misses on answerable reports | 0.637; at most 5 answerable reports lack the span (4 wrong, 1 abstention) | met |
| PPV ≥ 0.88 | 0.698 | missed, badly |
| F1 above A's and within 0.02 of A0's | 0.666: above A, 0.033 below A0 | missed |
| The bar stays out of reach (wrong < 10%, not ≤ 2%) | wrong 1.8%, abstain 0.5%: the bar is **met** | wrong, in the good direction |
| Disability gain survives (TP ≥ 15, PPV ≥ 0.85) | 26 TP, PPV 0.867 | met |
| Replay identical, cost unchanged | yes | met |

The hypothesis in 16.4 holds on dev: ignoring flag-N mentions brought recall back, and
sensitivity rose above A0's. Precision fell instead.

### 17.2 Why precision fell (diagnosis after the scores; counts and a private audit)

* **Most new false positives are not lexicon mentions.** 90 of the 108 false positives
  were tagged where the narrative has no lexicon mention of that criterion at all: 71
  hospitalisation, 15 death, 4 life-threatening.
* **A private audit of 30 of them** (a seeded sample, read locally, nothing committed)
  found that **all 30 are fragments of other words**. Examples:
  * `ized` inside "localized", "generalized" or "realized", tagged as hospitalisation;
  * a lone `d` at the start of "details", "diaphoretic" or "dead arm", tagged as death;
  * `a` inside "administered", tagged as hospitalisation.
* **A likely reason (not tested).** The tagger reads bytes, and the fragments look like the
  endings and starts of "hospital**ized**" and "**d**ied". In arm A, the flag-N mentions
  labelled O were many negative examples of those same bytes. 2c removed them.
* **How common fragments are.** Among spans at the selected tau, 65.4% of 2c's (530 of
  811) and 48.7% of A's (252 of 517) start or end inside a word.
* **Nothing checks for this.** No step in decoding or in the cue rules asks whether a span
  is a whole word.

Section 18 pre-registers a fix to decoding.

## 18. Phase 2d, pre-registered: whole-word decoding (written before any 2d score)

**The hypothesis (17.2).** Most of 2c's lost precision comes from spans that cover part of
a word. Forbidding them at decode time should remove those false positives and keep the
recall that 2c gained.

**The one change: a label may change only at a word boundary.**

* **Word bytes.** A byte is a word byte if it is an ASCII letter or digit, or any byte of
  128 or above (so a UTF-8 character never splits).
* **The rule.** Position t is *inside a word* when bytes t-1 and t are both word bytes. At
  such a position the Viterbi decoder allows only two moves:
  * O to O;
  * B-c or I-c to I-c, for the same kind c.
* **What it means for spans.** A span cannot start inside a word, and it cannot end inside
  one. Every span therefore covers whole words.
* **The truth table** (rows: the previous label; columns: the current label; inside a word):

| prev \\ cur | O | B-c | I-c | I-c' (other kind) |
|---|---|---|---|---|
| O | yes | no | no | no |
| B-c | no | no | yes | no |
| I-c | no | no | yes | no |

  At a word boundary, the 15 rules apply unchanged.
* **What does not change.** The rule is a decoding option (`--whole-words`), and its
  default is off. The following are all unchanged:
  * the weights and the logits;
  * the snapping;
  * the cue rules and the rulebook;
  * the 12-cell grid and the selection rule.

**Arms.**

* **2d (primary):** 2c's weights with whole-word decoding.
* **Ad (secondary):** arm A's weights with whole-word decoding.

Both are scored on all of dev and are post hoc in the same sense as 2c: the hypothesis came
from dev. Each is selected by the 15 rule on its own grid. The test run (9) freezes A0, A,
2c and 2d.

**Expectations (stated before any 2d score).**

* **No fragments.** 0 spans start or end inside a word. A unit test enforces this.
* **Precision returns.** 2d's PPV ≥ 0.85, against 2c's 0.698. Most of the 90 tagger-only
  false positives go away.
* **Recall mostly holds.** 2d's sensitivity ≥ 0.58, against 2c's 0.637. Some true spans
  were themselves fragments of a whole word (for example, only "hospital" of
  "hospitalized"). The rule must now either extend such a span or drop it.
* **F1 ≥ 0.69**, against A0's 0.699. That would put a learned extractor level with the
  lexicon.
* **The owner's bar stays met** for 2d: wrong ≤ 2% and abstain ≤ 2% on the 219 answerable
  reports.
* **Ad:** PPV above A's 0.834, and sensitivity within 0.02 of A's 0.514.
* **Replay** is identical, and the tagging cost rises by under 10%.

If 2d's PPV stays below 0.80, word fragments were not the main cause of the false
positives, and 18 will say so.

### 18.1 Results (dev; post hoc, as stated above)

* **The selected cells:**
  * 2d (2c's weights, whole words): step 3,000 @ 0.5;
  * Ad (A's weights, whole words): step 2,000 @ 0.5.
* **Spans:**
  * 2d has 501 spans at the selected tau, and Ad has 383. None starts or ends inside a
    word.
  * A has 48.7% fragments and 2c has 65.4%.
* **The comparison, on all 5,209 dev reports:**

| Arm | TP | FP | FN | Sensitivity | PPV | F1 | Bar: wrong | Bar: abstain |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| A0 (13.2) | 221 | 20 | 167 | 0.565 | 0.917 | 0.699 | 0% (by construction) | 0% |
| A (16) | 201 | 40 | 190 | 0.514 | 0.834 | 0.636 | 22.8% | 0% |
| 2c (17) | 249 | 108 | 139 | 0.637 | 0.698 | 0.666 | **1.8%** | **0.5%** |
| **2d** | 212 | 15 | 169 | 0.542 [0.493, 0.591] | **0.934** [0.894, 0.960] | 0.686 | 5.2% (11 of 219) | 3.7% (8 of 219) |
| Ad | 184 | 9 | 207 | 0.471 | 0.953 | 0.630 | 22.8% | 0% |

* **2d per criterion (TP / FP):**
  * hospitalised 197 / 12;
  * death 16 / 2;
  * disability 7 / 3 (2c had 26 / 4);
  * life-threatening 0 / 1.
* **Replay:** two whole-word passes over dev give byte-identical span files. The 5,209
  logits witnesses are equal to 2c's, which confirms that only the decoding changed.
* **Cost:** 138 to 147 s per dev pass, against 118 to 142 s for 2c. The slowest pass rose
  by 4%.

**Against the expectations in 18:**

| Expectation | Result | |
|---|---|---|
| No fragments | 0 of 501 (2d), 0 of 383 (Ad) | met |
| 2d PPV ≥ 0.85 | 0.934, above A0's 0.917 | met |
| 2d sensitivity ≥ 0.58 | 0.542 | missed |
| 2d F1 ≥ 0.69 | 0.686 | missed, narrowly |
| The owner's bar stays met | wrong 5.2%, abstain 3.7% | missed |
| Ad: PPV above A's, sensitivity within 0.02 of A's | 0.953; 0.471 (−0.043) | half met |
| Replay identical, cost up under 10% | yes | met |

**The falsification test.** PPV stayed above 0.80, so it does not fire. Word fragments
were the main source of 2c's false positives: 108 fell to 15.

### 18.2 Why recall fell (diagnosis after the scores; counts only)

* **14 answerable reports changed.** 2c got all 14 right ("serious"). 2d gets 7 of them
  wrong ("not serious") and abstains on the other 7. There were no other changes on
  answerable reports.
* **The same cause in every case.** For all 14, every 2c span of the needed criterion was
  a fragment, and 2d has no span of that criterion at all:
  * 11 hospitalisation;
  * 2 disability;
  * 1 death.
* **What this means.** Many of the tagger's correct detections are themselves part of a
  word: it marks only some of the bytes of the right word. The hard rule cannot cut a word,
  and extending the span to the whole word costs more probability than tagging nothing.
  So the decoder drops the detection.
* **So the two kinds of fragment differ.** The fragments that are false positives sit on
  the wrong word ("ized" inside "localized"). The fragments that are true positives cover
  part of the right word. A rule that keeps the second kind and drops the first must look
  at how much of the word the span covers.

## 19. Phase 2e, pre-registered: majority-of-word snapping (written before any 2e score)

**The one change.** Decode exactly as in 15 (2c's weights, no whole-word rule). Then snap
each decoded span to whole words:

1. **Words** are maximal runs of word bytes (18), clipped to the window.
2. **Keep or drop each word.** For each word the span touches, keep the word if the span
   covers **more than half** of its bytes. This fixed majority threshold is not tuned.
3. **Snap.** The span becomes the run from the first kept word's start to the last kept
   word's end. If no word is kept, the span is dropped.
4. **The score** is the mean of P(B-c) + P(I-c) over the snapped span, as before. The
   12-cell grid and the selection rule are unchanged.

The examples from 17.2 come out as follows:

| Span | Word | Coverage | Result |
|---|---|---|---|
| `ized` | localized (9 bytes) | 4 of 9 | dropped |
| `ized` | realized (8 bytes) | 4 of 8, not more than half | dropped |
| `d` | details | 1 of 7 | dropped |
| `hospitaliz` | hospitalized | 10 of 12 | kept, snapped to the whole word |

As with 2d, this is a decoding option that leaves the weights and logits untouched.
*Clarified during implementation, before any 2e score:*

* Two spans of one criterion can snap onto overlapping bytes, for example when the tagger
  split one word into two runs. Those spans are merged, so one word gives one fact.
* Words are clipped to the window, so only the window's bytes count toward a word.
* The option is `run_a.py tag --majority-words`. It cannot be combined with
  `--whole-words`.

**Expectations (stated before any 2e score).**

* No fragments.
* PPV ≥ 0.88.
* Sensitivity ≥ 0.60.
* F1 ≥ 0.72, which would be above A0's 0.699.
* The owner's bar is met: wrong ≤ 2% and abstain ≤ 2%.
* Disability TP ≥ 15.
* Replay is identical.

**Forking paths, stated before the score.** 2e is the fourth dev look at the learned
extractor (A, 2c, 2d, 2e) and the **last decoder change before the test run**. The arm that
goes to test beside A0 is fixed now:

* the arm, among A, 2c, 2d and 2e, that meets the owner's bar on dev and has the highest
  F1;
* if none meets the bar, the arm with the highest F1.

Test (9) is run once, with that choice frozen.

### 19.1 Results (dev; post hoc, as stated above)

* **Spans.** The selected cell is step 3,000 @ 0.3. It has 538 spans at that tau, and none
  starts or ends inside a word.
* **The comparison, on all 5,209 dev reports:**

| Arm | TP | FP | FN | Sensitivity | PPV | F1 | Bar: wrong | Bar: abstain |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| A0 (13.2) | 221 | 20 | 167 | 0.565 [0.516, 0.614] | 0.917 [0.875, 0.946] | 0.699 | 0% (by construction) | 0% |
| A (16) | 201 | 40 | 190 | 0.514 | 0.834 | 0.636 | 22.8% | 0% |
| 2c (17) | 249 | 108 | 139 | 0.637 | 0.698 | 0.666 | **1.8%** | **0.5%** |
| 2d (18) | 212 | 15 | 169 | 0.542 | 0.934 | 0.686 | 5.2% | 3.7% |
| **2e** | 231 | 22 | 157 | **0.591** [0.541, 0.638] | **0.913** [0.872, 0.942] | **0.717** | 4.6% (10 of 219) | 0.5% (1 of 219) |

* **2e per criterion (TP / FP):**
  * hospitalised 203 / 15;
  * death 16 / 6;
  * disability 19 / 4;
  * life-threatening 0 / 1.
* **Replay:** two passes over dev give byte-identical span files. The logits witnesses
  equal 2c's.
* **Cost:** 135 to 138 s per dev pass.

**Against the expectations in 19:**

| Expectation | Result | |
|---|---|---|
| No fragments | 0 of 538 | met |
| PPV ≥ 0.88 | 0.913 | met |
| Sensitivity ≥ 0.60 | 0.591 | missed, narrowly |
| F1 ≥ 0.72 | 0.717 | missed, narrowly (above A0's 0.699) |
| Bar met (wrong ≤ 2%, abstain ≤ 2%) | wrong 4.6%, abstain 0.5% | missed |
| Disability TP ≥ 15 | 19 | met |
| Replay identical | yes | met |

**What 2e shows.** The learned byte-level extractor with majority snapping has the best F1
on dev of any arm. It is also the first to beat the lexicon arm A0 on sensitivity (+2.6
points) at about the same PPV (0.913 against 0.917). The confidence intervals overlap
widely, so this is not a demonstrated improvement.

**Where it falls short of the owner's bar.**

* 2e is wrong on 10 of the 219 answerable reports; 2c is wrong on 4.
* Counts only: 5 reports that 2c got right became wrong or abstained under 2e:
  * 4 of them are hospitalisation and 1 is death;
  * in all 5, 2c's only spans of that criterion were fragments that cover half a word or
    less.
* The majority rule drops such fragments by design: they are exactly the shape of the
  false positives.

**The arm that goes to test, by the rule fixed in 19 before this score.** Only 2c meets
the owner's bar on dev, so **2c is the primary learned arm for the single test run**.

* A0 runs beside it, as fixed.
* A, 2d and 2e are frozen with it and reported on test as secondary arms. No claim rests
  on them, and nothing is selected from their test numbers.
* The decoder will not change again before test.
