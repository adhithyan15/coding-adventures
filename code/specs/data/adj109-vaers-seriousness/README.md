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
