# ADJ110 — myocarditis and pericarditis from VAERS narratives: provenance graphs, CPU reasoning

Status: **phase 0 (this spec).** No code, no labels and no model run exist yet. The 2019
counts in section 3 were computed locally; only the counts are recorded here.

## 1. Why this experiment

ADJ107 and ADJ109 showed the stack on real, messy text:

* a small byte-level CPU extractor cites the bytes it reads;
* a deterministic rulebook decides;
* typed abstention takes the place of guessing;
* every run replays bit for bit.

Their facts were flat, one mention at a time. This experiment is the first where the
facts must be **linked**. It is also the first chosen so that **specialists, here
cardiologists, own the reasoning**:

```
narrative (messy, human-written)
    │  extractor: small CPU model; mentions, values and relations, each cited    (neural, recorded)
    ▼
provenance graph (ADJ-PROVENANCE-GRAPH): nodes and edges with byte spans
    │  verifier V1–V10                                                           (deterministic)
    ▼
rulebook: the CDC case definitions, in Adj-Lang with constraint solving          (deterministic, CPU)
    │
    ▼
probable or confirmed myocarditis, pericarditis, myopericarditis, not a case, or a
typed abstention, plus a derivation whose every leaf is a cited span
```

### 1.1 Why myocarditis after mRNA vaccination

* **It matters to cardiologists, and it is their kind of reasoning.** Grading needs:
  * symptoms;
  * troponin against its upper limit of normal;
  * ECG, echocardiogram and cardiac MRI findings;
  * the exclusion of other causes.

  Clinicians weigh these every day, and the case definitions spell the weighing out.
* **The definitions are published.** CDC published working case definitions for acute
  myocarditis (probable and confirmed) and acute pericarditis. They were used to review
  VAERS reports after mRNA COVID-19 vaccination in 2021. They are US government
  publications.
* **The facts are relational.** "Troponin 2.3 (ref < 0.04) on day 2 after dose 2" is
  three links: a value to its test, a limit to its value, a date to a dose. A flat fact
  list cannot hold them. A provenance graph can, and the comparisons and date arithmetic
  are constraint problems that adj-lang already solves.
* **There is enough data, but only from 2021 on.** See section 3.

### 1.2 The questions

1. **Agreement.** Can a small CPU extractor that emits provenance graphs, plus a
   deterministic rulebook, grade VAERS myocarditis and pericarditis reports so that
   cardiologists agree with it about as well as they agree with each other?
2. **Graph against flat.** Does the graph beat a flat fact list built from the same
   mentions with the edges removed (arm F, section 8)? This is the first direct test of
   the graph format.
3. **Cost against local LLMs.** How do accuracy and CPU cost compare with local
   open-weights LLMs, asked either to grade directly or to emit the graph for our
   rulebook?
4. **Correction.** When a cardiologist marks a decision wrong, can the record blame one
   layer, can the fix be made quickly, and is its effect on every other report known
   before it ships (section 11)?

### 1.3 What this experiment does not claim

* **No causality.** Meeting a case definition says the condition is documented. It says
  nothing about whether the vaccine caused it.
* **No incidence and no safety signal.** VAERS is passive reporting: under-reported,
  stimulated by publicity, and unverified. Nothing here estimates rates.
* **No clinical use.** This is a research pipeline for reviewing reports, not for
  diagnosing patients.

## 2. Data, terms and privacy

### 2.1 Source and acquisition

ADJ107 2.1–2.2 applies unchanged:

* the owner downloads each VAERS yearly zip by hand;
* code never fetches VAERS data;
* each zip is pinned by sha256 in `data/MANIFEST.json`.

This experiment needs **2021**, and 2022 if possible (section 3).

### 2.2 MedDRA (the gate carried from ADJ108 2.2)

Until the owner clears MedDRA use:

* the screen is narrative-only (4.1);
* silver labels come only from narrative lexicons and deterministic code.

The VAERS vaccine fields (`VAX_TYPE`, `VAX_MANU`, `VAX_DOSE_SERIES`, `VAX_DATE`) are not
MedDRA and may be used.

### 2.3 Privacy and commits

ADJ107 2.4 applies unchanged. Never committed:

* narrative text or quotes, and `VAERS_ID`s;
* per-report labels, graphs, grades or predictions;
* clinician grading sheets.

Results are counts, rates, intervals and digests. Per-report output goes through
`open_private`.

### 2.4 The case definitions' text

The definitions are in a CDC MMWR report:

* Gargano JW et al., "Use of mRNA COVID-19 Vaccine After Reports of Myocarditis Among
  Vaccine Recipients: Update from the Advisory Committee on Immunization Practices —
  United States, June 2021";
* MMWR 2021;70(27):977–982;
* the citation is to be confirmed against the document the owner supplies.

The rulebook implements the definitions' **logic** as code and cites the source. The
working transcription in 6.2 is a paraphrase from memory. This environment cannot fetch
cdc.gov, so the owner supplies the published text. The transcription is then checked
line by line against it before the rulebook freezes (6.4).

## 3. Feasibility (computed locally; counts only)

On the 2019 VAERS narratives, with a narrative-only screen, out of 50,742 reports:

| Mentioned in the narrative | Reports |
|---|---:|
| myocarditis, myopericarditis or perimyocarditis | 22 |
| pericarditis | 29 |
| troponin | 26 |
| myocarditis and troponin | 9 |

2019 is far too small to train or evaluate on, which was expected: the mRNA vaccine
reports start in 2021. Phase 1b computes the same counts on 2021 once the owner supplies
the zip, and sizes the splits from them. If 2021 alone gives fewer than 1,500 screened
reports, 2022 is added before any split is drawn.

## 4. Population and splits

### 4.1 Screen

* **S-text:**
  * a COVID-19 mRNA vaccine record (`VAX_TYPE` and `VAX_MANU`);
  * a narrative-lexicon hit for myocarditis, pericarditis, myopericarditis or
    perimyocarditis, chest pain with troponin, or chest pain with an ECG, echo or MRI
    finding.
* **Lexicons** are mined on train only, as in ADJ109.
* **The screen's recall cannot be measured without gold.** So it is reported with that
  caveat, and the clinician sample (9) draws a small stratum from reports that pass the
  vaccine filter but not the lexicon, to estimate what the screen misses.

### 4.2 Splits

* **Unit:** the report.
* **Assignment:** a seeded hash of `VAERS_ID` puts each report in train (70%), dev (15%)
  or test (15%).
* **Siblings:** follow-up reports of the same event share a split; the VAERS ID series
  links them.
* **Clinician gold** is drawn from dev and test only (9).
* **Test** is read once (12).

## 5. The graph for this task (vocabulary and schema)

Per ADJ-PROVENANCE-GRAPH 3. Every node and edge cites its bytes, and the extractor never
computes (3.4 there).

### 5.1 Node types

| Group | `type` values |
|---|---|
| symptoms | `chest_pain`, `chest_pressure`, `dyspnea`, `pleuritic_pain`, `palpitations`, `syncope`; for children also `irritability`, `vomiting`, `poor_feeding`, `tachypnea`, `lethargy` |
| tests | `troponin_test` (with subtype I, T, hs, unknown), `ecg`, `echo`, `cardiac_mri`, `biopsy`, `crp`, `esr`, `bnp` |
| findings | `st_change`, `t_wave_change`, `pr_depression`, `arrhythmia`, `conduction_delay`, `reduced_function`, `wall_motion_abnormality`, `pericardial_effusion`, `pericardial_rub`, `lge` (late gadolinium enhancement), `myocardial_edema`, `histology_myocarditis`, `normal_result` |
| values | `Quantity` nodes (a result or a reference limit), `TimeRef` nodes (dates, "day 2", "2 days after") |
| events | `vaccine_dose` (with a dose number when stated), `symptom_onset`, `admission` |
| statements | `dx_myocarditis`, `dx_pericarditis`, `dx_myopericarditis` (a clinician's diagnosis as reported); `elevated_word` ("elevated", "positive", "high") |
| alternatives | `covid_infection`, `other_viral`, `coronary_disease`, `ischemia`, `autoimmune`, `drug_cause`, `other_cause` |
| subjects | `Entity` nodes: `patient`, `other_person` |
| abstention | `untyped` (ADJ-PROVENANCE-GRAPH 3.5) |

### 5.2 Edge relations (the task schema; V5 enforces the endpoint types)

| `rel` | From → to | Example cue |
|---|---|---|
| `result_of` | Quantity → test | "troponin **of** 2.3", "troponin**:** 2.3" |
| `limit_of` | Quantity (reference) → Quantity (result) | "(**ref <** 0.04)", "**normal <**" |
| `finding_of` | finding → test | "**ECG showed** ST elevation" |
| `at_time` | test, finding, symptom or event → TimeRef | "**on** 5/3", "**day** 2" |
| `dose_of` | TimeRef or `vaccine_dose` → `vaccine_dose` | "**after dose** 2" |
| `about_subject` | any mention → Entity | "**his father** had an MI" |
| `excludes` | test or `normal_result` → alternative | "cath **showed no** coronary disease" |
| `qualifies` | `elevated_word` → test | "**elevated** troponin" |

Negation and uncertainty are the node's `polarity`, set by deterministic cue rules as in
ADJ109 5.1. History and family history are its `modality`.

## 6. The rulebook

### 6.1 Inputs and outputs

* **Input:** the verified graph, lowered to `node/6`, `value/3` and `edge/6`
  (ADJ-PROVENANCE-GRAPH 6).
* **Output, myocarditis:** `confirmed`, `probable`, `not_a_case` or `insufficient(reason)`.
* **Output, pericarditis:** `case`, `not_a_case` or `insufficient(reason)`.
* **Myopericarditis:** reported when both meet.

### 6.2 Working transcription (paraphrased; verified before freeze, 6.4)

**Acute myocarditis, probable:**

* ≥ 1 new or worsening symptom:
  * chest pain, pressure or discomfort;
  * shortness of breath or pain on breathing;
  * palpitations;
  * syncope;
  * in children, also the listed nonspecific symptoms;
* **and** ≥ 1 new finding:
  * troponin above the upper limit of normal;
  * ECG or rhythm-monitoring findings consistent with myocarditis;
  * abnormal cardiac function or wall motion on echocardiogram;
  * cardiac MRI findings consistent with myocarditis;
* **and** no other identifiable cause.

**Acute myocarditis, confirmed:**

* the symptoms above;
* **and** either:
  * histopathological confirmation; or
  * cardiac MRI findings consistent with myocarditis **together with** troponin above
    the upper limit of normal;
* **and** no other identifiable cause.

**Acute pericarditis:** ≥ 2 of:

* acute chest pain of the pericardial type;
* a pericardial rub;
* new ST elevation or PR depression;
* a new or worsening pericardial effusion on echo or MRI.

### 6.3 Points that need clinicians' policy (defaults stated; clinicians decide)

These are where a definition meets real narratives. Each is a named, versioned rule.
The default holds until the clinicians change it, and every change is logged with its
blast radius (11).

| Point | Default | Typed abstention when undecidable |
|---|---|---|
| **Troponin with no stated limit** | "Above the limit" needs one of: a stated reference limit and a solver-proved comparison in the same dimension; or a narrative `elevated_word` qualifying the test. A bare number is not enough. | `insufficient(troponin_limit_unknown)` |
| **Assay-specific default limits** | none. A table of default limits by assay is a clinician decision, added as cited facts if they choose. | — |
| **"No other identifiable cause"** | met unless an affirmed, patient-subject alternative cause is documented. The derivation states "no alternative cause documented", so the reader sees it is absence, not exclusion. | `insufficient(alternative_cause_uncertain)` when an alternative is mentioned as uncertain |
| **ECG or MRI "consistent with" myocarditis** | the finding types in 5.1 count; the mapping table is clinician-owned | `insufficient(finding_unclear)` for an `untyped` mention attached to an ECG or MRI |
| **Onset window** | the definitions have none. Time from dose to onset is computed when both dates are cited and is reported. A window filter (primary: 0–7 days) is a separate, labelled analysis, never part of the grade. | — |

### 6.4 Verification and two implementations

* **The transcription check.** Before the freeze, every clause of 6.2 is checked against
  the published text the owner supplies. Every divergence is fixed and listed in the
  changelog. This is a gate.
* **Two implementations.** As in ADJ109 5.3 and ADJ108 5.4, the rules are written in
  Adj-Lang (`rulebook/myocarditis.adj`, using `adj-constraint-solver` for comparisons and
  dates) and as a Python reference.
* **The equivalence test** enumerates bounded graphs (up to 4 findings, 2 values and
  2 dates per report) and requires identical outputs and derivations. A negative
  control (one rule broken on purpose) must fail it.

## 7. Labels

### 7.1 Silver (training; train split only)

Licensed real text plus deterministic code:

* narrative lexicons for mentions;
* the value and date readers;
* structural relation rules, for example a number followed by a unit, or "(ref < x)"
  after a value.

Where deterministic code cannot link mentions, a **local, permissively licensed
open-weights model** (the same pinned Qwen3-8B GGUF as ADJ109, Apache-2.0) proposes
edges as a teacher, on train only:

* its output must pass the verifier (V1–V10);
* it is recorded with its model digest.

Claude writes the code, prompts and audits. It never writes training sentences or labels.

### 7.2 Gold (evaluation only)

Cardiologists, double-graded (9):

* the report-level grade;
* the findings, as a checklist per report, with no span marking needed.

Until gold exists, development is measured by:

* **a precision audit of extracted nodes and edges** on a seeded dev sample, read
  privately. These audit judgments are evaluation, never training data;
* **the equivalence and replay checks**;
* **an agreement-free sanity check:** how often the graph reaches a grade, against
  typed abstentions by reason.

Report-level accuracy is **not claimed** before clinician gold exists.

### 7.3 Answerable reports (the owner's bar)

A report is **answerable** when the clinicians' gold findings are enough to grade it.
On answerable reports the pipeline may not abstain. The owner's bar is that wrong
answers plus abstentions on answerable reports are each ≤ 2%.

## 8. Arms

| Arm | Reads | Decides |
|---|---|---|
| **G0** | deterministic graph builder: lexicons, readers, structural edges | rulebook |
| **G** | the small learned extractor: mentions plus the relation head (ADJ-PROVENANCE-GRAPH 7) | rulebook |
| **F** | G's mentions with every semantic edge removed (a flat list; the rules link by sentence co-occurrence) | rulebook |
| **L-direct** | a local LLM (Qwen3-8B, Phi-4-mini) grades directly and quotes its evidence | the LLM |
| **L-graph** | a local LLM emits PG-JSON in the 5.x schema; it is verified (V1–V10) | rulebook |
| **Oracle** | the clinicians' gold findings | rulebook |

* **G against F** answers question 2: what do the edges add?
* **Oracle** separates "read wrong" from "reasoned wrong".
* **L-graph** tests whether a large model is better used as a reader for our rulebook
  than as a judge.

## 9. The clinician collaboration

### 9.1 Tasks and time

| Task | What a cardiologist does | Size |
|---|---|---|
| T1 grading | Grades each report: confirmed, probable, not a case or cannot tell. Ticks the findings present. Blind to every arm. | 200 reports each, the same 200 for both graders; about 3 min each, about 10 h |
| T2 adjudication | The two graders resolve their disagreements together; this sets the gold | about 1–2 h |
| T3 trace audit | Reads the derivations for a sample of the pipeline's decisions and marks each step right or wrong | 50 derivations, about 2 h |
| T4 policy | Decides the points in 6.3 | 1 meeting |

The sample is stratified:

* by the G0 grade;
* plus the screen-miss stratum (4.1);
* drawn by seed from dev, with a separate test sample for the single test run.

### 9.2 Blinding

* T1 shows only the narrative and the vaccine fields. No grade, graph or LLM output is
  visible.
* T3 comes after T1 and T2 are locked.

### 9.3 The grading kit

* **Format:** a self-contained local HTML file.
* **What it holds:** the narratives, plus a form whose answers are saved to a local
  file.
* **Where it lives:** generated on the owner's machine and handed over directly. It
  holds no network code, and nothing leaves the graders' and owner's machines.
* **Narratives are untrusted.** Anyone can file a VAERS report, so:
  * narratives are inserted only as escaped text (`textContent`, never `innerHTML`);
  * the page carries a restrictive Content Security Policy, with no network
    connections and no external images;
  * a test with a hostile narrative fixture (markup, script, an external image) proves
    nothing executes or loads.

### 9.4 Ethics and authorship

* **Data:** VAERS public data is de-identified and public. Graders should still confirm
  with their institution whether review is needed.
* **Authorship:** the clinicians are co-authors for T1–T4. They own the policy rules in
  6.3, which are named and versioned under their decision.

## 10. Metrics

* **Grades against the clinician consensus (gold):**
  * accuracy;
  * weighted Cohen's kappa;
  * per-class sensitivity and PPV.

  Each has a Wilson or bootstrap interval. The clinicians' own inter-rater kappa is the
  ceiling.
* **The owner's bar** on answerable reports (7.3).
* **Reading accuracy:** node and edge precision and recall against the gold findings,
  per type and per relation.
* **Provenance:**
  * the share of cited spans that re-derive their node or value (expected 100%; it is a
    gate);
  * the share of edges by origin;
  * V9's unaccounted bytes.
* **Replay:** byte-identical graphs, decisions and derivations on a second run.
* **Cost:**
  * CPU milliseconds per report and peak RSS, end to end;
  * the LLM arms on the same machine, with core counts stated.

## 11. The correction loop (phase 4; pre-registered before it runs)

For each decision the clinicians mark wrong in T3, or found wrong against gold:

1. the layer the record blames (ADJ-PROVENANCE-GRAPH 8);
2. the fix, and the time it took;
3. the blast radius: the exact set of other decisions that change across all screened
   reports, computed before merge;
4. whether the regression set (all adjudicated reports) still passes.

The same errors are then corrected in the L-direct arm by prompt revision. That is the
fair comparison: the change on the same regression set is measured, but it can only be
measured after the change, not bounded before it.

## 12. Freeze and the single test run

ADJ107 6.5 and ADJ109 9 apply. Frozen at one commit:

* the lexicons, cue rules and readers;
* the extractor weights (by digest);
* the rulebook (both implementations) and the clinician policy rules;
* the thresholds;
* the LLM prompts and decoding.

Then:

* test runs once;
* everything is reported, including failures;
* nothing is tuned afterwards.

## 13. Phases

| Phase | Content | Needs from the owner |
|---|---|---|
| 0 | this spec and [ADJ-PROVENANCE-GRAPH](../../ADJ-PROVENANCE-GRAPH.md) | — |
| 1a | PG-1 and PG-2: the PG-JSON reference, verifier and lowering, and the proof that ADJ109's 5,209 dev decisions are identical through the graph path | nothing (2019 is local) |
| 1b | ingest 2021 (and 2022 if needed): feasibility counts, the screen, splits, lexicons on train, the G0 builder; the rulebook in Python and Adj-Lang with the equivalence test; the transcription check (6.4) | the VAERS 2021 zip; the MMWR report's text; the MedDRA decision (shared with ADJ108) |
| 1c | PG-3: the Rust PG-JSON validator and the cross-implementation check | — |
| 2 | the extractor (G) with the relation head on CPU; the F ablation; the L-direct and L-graph arms; development measures (7.2) on dev | — |
| 3 | clinician T1–T4 on the dev sample; the policy rules settled; freeze; the single test run, with the test-sample grading | clinicians |
| 4 | the correction-loop study (11) | clinicians |
| 5 | a shared backbone across ADJ109 and ADJ110 (and ADJ108 when it runs): one encoder with per-task heads, against separate models. This is the first point on the scaling curve toward general decomposition. | — |

## 14. Expectations (stated before any phase-1 code)

* **PG-2:** the graph path reproduces ADJ109's dev decisions exactly (5,209 of 5,209),
  and the negative control fails.
* **Provenance:** 100% of cited spans re-derive. Inferred edges are under 10% of the
  edges in G0.
* **G against F:**
  * the graph gets more answerable reports right than the flat list;
  * most of the gain is in `probable` against `confirmed`, and in troponin against its
    limit.

  We expect F to wrongly pair values with tests in multi-test sentences.
* **Abstention:** the most common typed abstention is `troponin_limit_unknown`, because
  narratives often give a troponin value without its limit. How common it is will shape
  the clinicians' policy decision in 6.3.
* **Cost:** the extractor plus the rulebook run in under 100 ms per report on one core,
  at least 100 times cheaper than L-direct on the same machine.
* **Against clinicians:** G's kappa with the consensus falls within 0.1 of the
  clinicians' kappa with each other. This is the claim the paper would rest on, and it
  can fail.
