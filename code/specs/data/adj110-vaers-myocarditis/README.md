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
* MMWR 2021;70(27):977–982, Table 1;
* confirmed against the PDF the owner supplied on 2026-12-18. The PDF is pinned by
  sha256 in `data/MANIFEST.json` and is not committed.

The rulebook implements the definitions' **logic** as code and cites the source; it does
not reproduce the table's wording.

* **Phase 0.** The transcription was a paraphrase from memory, because this environment
  cannot fetch cdc.gov.
* **2026-12-18.** It was checked clause by clause against the owner-supplied table, and
  seven divergences were corrected (6.5).

## 3. Feasibility (computed locally; counts only)

On the 2019 VAERS narratives, with a narrative-only screen, out of 50,742 reports:

| Mentioned in the narrative | Reports |
|---|---:|
| myocarditis, myopericarditis or perimyocarditis | 22 |
| pericarditis | 29 |
| troponin | 26 |
| myocarditis and troponin | 9 |

2019 is far too small to train or evaluate on, which was expected: the mRNA vaccine
reports start in 2021.

**2021** (the owner's zip, pinned in `data/MANIFEST.json`), using the same kind of
narrative regexes and only the vaccine fields, not MedDRA:

| | Reports |
|---|---:|
| all reports in the 2021 data file | 768,704 |
| with a COVID-19 mRNA vaccine record (Pfizer-BioNTech or Moderna) | 660,536 |
| ... whose narrative mentions myocarditis (or myo-, peri-myocarditis) | 2,962 |
| ... pericarditis | 1,874 |
| ... either | 4,317 |
| ... myocarditis and troponin | 1,018 |
| ... myocarditis and a cardiac MRI | 406 |
| ... troponin | 2,655 |
| ... chest pain, pressure, discomfort or tightness | 25,102 |
| **pass the S-text screen (4.1)** | **7,064** |

* **Narrative length** of screened reports: median 576 bytes, 90th percentile 2,990,
  maximum 28,928.
* **2022 is not needed.** 7,064 screened reports is above the 1,500 needed before any
  split. This is a first approximation: the screen's lexicons are re-mined on train in
  phase 1b, so the final count will differ.

## 4. Population and splits

### 4.1 Screen

* **S-text:**
  * a COVID-19 mRNA vaccine record (`VAX_TYPE` and `VAX_MANU`);
  * a narrative-lexicon hit for myocarditis, pericarditis, myopericarditis or
    perimyocarditis, chest pain with troponin, or chest pain with an ECG, echo or MRI
    finding.
* **The seed screen (v1)** is the feasibility screen of section 3, fixed in
  `builder/screen.py` before any split exists. It matches on `SYMPTOM_TEXT`:

  | Pattern | Matches (case-insensitive, word-bounded) |
  |---|---|
  | myo | myocarditis, myo-/peri-myocarditis, myopericarditis, perimyocarditis |
  | peri | pericarditis |
  | trop | troponin, trop, TnT, TnI |
  | chest | chest pain, pressure, discomfort or tightness |
  | test | ECG, EKG, echo, echocardiogram, MRI, CMR |

  A report passes when it matches myo or peri, or chest together with trop or test.
  "Chest pain with an ECG, echo or MRI *finding*" is approximated by chest pain with a
  *mention* of the test. The seed screen therefore errs towards inclusion, and the
  rulebook decides.
* **Lexicons** for the extractor and the silver labels are mined on train only, as in
  ADJ109. A re-mined screen, if adopted, is applied to train, dev and test alike and
  reported beside the seed screen. It never moves a report between splits.
* **The screen's recall cannot be measured without gold.** So it is reported with that
  caveat, and the clinician sample (9) draws a small stratum from reports that pass the
  vaccine filter but not the lexicon, to estimate what the screen misses.

### 4.1a Fields kept per report

The document the graph is built over is the narrative `SYMPTOM_TEXT`. Three more
free-text fields are kept, locally only, because they carry evidence the definitions need
and they are not MedDRA:

| Field | Why |
|---|---|
| `LAB_DATA` | Troponin values and reference limits, ECG, echo and MRI results are often written here rather than in the narrative. |
| `HISTORY`, `CUR_ILL` | Alternative causes (a prior myocarditis, a current viral illness, coronary disease). |

How these fields join the document is decided in 5.3: separate `Section` nodes over one
byte string with a fixed layout, so every span still cites exact bytes. The builder reports how many screened reports have
each field non-empty and how many have a troponin mention only in `LAB_DATA`. Structured
fields kept: `AGE_YRS` (the child alternative applies under 12), `SEX`, `VAX_DATE`,
`ONSET_DATE`, `NUMDAYS`, and from the vaccine CSV the manufacturer and `VAX_DOSE_SERIES`.

### 4.2 Splits

* **Unit:** the report (a `VAERS_ID`; the 2021 data file has one row per id, checked by
  the builder).
* **Groups first:** duplicate and near-duplicate narratives are grouped with ADJ107's
  MinHash grouping (ADJ107 5.1), run over the screened reports, and a whole group goes to
  one split. Templated manufacturer reports cannot then leak between train and test.
  This replaces the phase-0 line "the VAERS ID series links siblings". VAERS has no field
  that links follow-up reports of one event, and near-duplicate grouping is the
  available proxy.
* **Assignment:** a seeded hash of the group key (salt `adj110-split-v1`) puts each group
  in train (70%), dev (15%) or test (15%).
* **Clinician gold** is drawn from dev and test only (9).
* **Test** is read once (12).

### 4.3 The build (phase 1b; `results/build_2021.json`, counts only)

`builder/build.py` reads the pinned 2021 zip, streams the data CSV, applies the seed
screen and groups and splits the screened reports.

| | Reports |
|---|---:|
| rows in the data CSV (one per `VAERS_ID`; no duplicate `VAERS_ID#ORDER`) | 768,704 |
| with a COVID-19 mRNA vaccine record | 660,536 |
| pass the seed screen | **7,064** |
| ... through myocarditis or pericarditis | 4,317 |
| ... through chest pain with troponin or a cardiac test | 2,747 |
| near-duplicate groups | 6,401 (the largest has 149 members) |
| train / dev / test | 4,881 / 1,040 / 1,143 |
| `LAB_DATA` non-empty | 5,490 |
| troponin mentioned in `LAB_DATA` but not in the narrative | **793** |
| aged under 12 (the child alternative) / age missing | 45 / 314 |

The screen counts equal the feasibility counts of section 3, which is a check on the
builder.

The test share (16.2%) is above 15% because whole groups move together, and one
templated group of 149 reports hashed to test.

793 reports carry their troponin only in `LAB_DATA`, so the document must include it
(4.1a). A graph over the narrative alone would miss the troponin evidence for about one
screened report in nine.

## 5. The graph for this task (vocabulary and schema)

Per ADJ-PROVENANCE-GRAPH 3. Every node and edge cites its bytes, and the extractor never
computes (3.4 there).

### 5.1 Node types

| Group | `type` values |
|---|---|
| symptoms | `chest_pain`, `chest_pressure`, `dyspnea`, `pleuritic_pain`, `palpitations`, `syncope`; for children also `irritability`, `vomiting`, `poor_feeding`, `tachypnea`, `lethargy` |
| tests | `troponin_test` (with subtype I, T, hs, unknown), `ecg`, `echo`, `cardiac_mri`, `biopsy`, `crp`, `esr`, `bnp` |
| ECG findings (the three myocarditis groups of 6.2, plus pericarditis) | `st_elevation`, `st_t_abnormality` (other ST-segment or T-wave changes), `pr_depression`, `arrhythmia` (atrial, supraventricular or ventricular; paroxysmal or sustained), `conduction_delay` (AV nodal or intraventricular) |
| other findings | `reduced_function`, `wall_motion_abnormality`, `pericardial_effusion` (with "new or worsening" as an attribute), `pericardial_rub`, `mri_consistent` (the narrative says the MRI is consistent with myocarditis or meets Lake Louise criteria), `lge` (late gadolinium enhancement), `myocardial_edema`, `histology_myocarditis`, `autopsy`, `normal_result` |
| values | `Quantity` nodes (a result or a reference limit), `TimeRef` nodes (dates, "day 2", "2 days after") |
| events | `vaccine_dose` (with a dose number when stated), `symptom_onset`, `admission` |
| statements | `dx_myocarditis`, `dx_pericarditis`, `dx_myopericarditis` (a clinician's diagnosis as reported); `elevated_word` ("elevated", "positive", "high") |
| alternatives | `covid_infection`, `other_viral`, `coronary_disease`, `ischemia`, `autoimmune`, `drug_cause`, `other_cause` |
| subjects | `Entity` nodes: `patient`, `other_person` |
| structured fields | the age (`AGE_YRS`) and the vaccine fields are attached to the `Document` node as cited structured values. They have no narrative span: their provenance is the CSV field. |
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

### 5.3 The G0 builder (phase 1b)

G0 is the deterministic arm (8). It turns a report into a verified graph with no learned
part, and it is the baseline the learned extractor must beat. The design follows ADJ109's
arm A0. The patterns are code written by Claude, never training text. They are developed
and audited on the train split only, and dev is not read until G0 is frozen.

**The document.** Each report becomes one byte string `D` with a fixed layout. The four
free-text fields always appear in the same order, each under an ASCII header line:

```
SYMPTOM_TEXT:\n<narrative>\n\nLAB_DATA:\n<lab data>\n\nHISTORY:\n<history>\n\nCUR_ILL:\n<current illness>\n
```

* A field's bytes are copied unchanged from the build (`reports.jsonl`).
* An empty field keeps its header, so the layout never moves.
* Each field is cut on a character boundary to a fixed cap. On train these caps keep
  94–99% of each field whole:

  | Field | Cap (bytes) | Cut on train (of 4,881) |
  |---|---|---|
  | `SYMPTOM_TEXT` | 4,000 | 280 (5.7%) |
  | `LAB_DATA` | 1,500 | 151 (3.1%) |
  | `HISTORY` | 500 | 71 (1.5%) |
  | `CUR_ILL` | 300 | 39 (0.8%) |

  The build reports the exact counts. With headers, `D` is at most 6,360 bytes.
* Every arm reads the same `D`, so the arms are compared on the same text, as in
  ADJ107 6.2a.

**Sections (a provenance-graph format addition; ADJ-PROVENANCE-GRAPH 3.2, V4).**
* **The nodes.** Each non-empty field becomes a `Section` node. Its type is the field
  name in snake case (`symptom_text`, `lab_data`, `history`, `cur_ill`) and its span is
  the field's bytes.
* **The tree.** The `Contains` tree becomes Document → Section → Sentence → mention.
* **Headers.** Header lines and separators are structural bytes that no mention covers.
  The V9 measure counts them, and G0 reports them separately.
* **Gate.** No rule reads Section membership until the layout check (ADJ-PROVENANCE-GRAPH
  PG-1.2) proves each Section is the field it names.
* **Why.** A mention's section is then a path in the graph. "Troponin only in
  `LAB_DATA`" and "the alternative is in `HISTORY`" become queries, not string tests.
* **Rollout.** The format change is made in the Rust crate and the Python reference in
  one PR, and the PG-3 cross-check gains mutation classes for sections. *(Done, PG-1.1:
  ADJ-PROVENANCE-GRAPH 10.2. Sections may not overlap, and an empty field gets no
  Section node. Rust and Python agree on all 24,012 cross-check graphs.)*

**Mentions.** Each node type of 5.1 has one regular expression. Values (`Quantity`,
`TimeRef`) come from the PG-1 readers (`pgraph/values.py`). Candidate variants are found
by deterministic counts on train:
* the tokens next to seed terms, such as the words before a number in a troponin
  sentence;
* the spellings of each test and finding.

Only the counts and the chosen patterns are committed. No narrative text is committed.
**Precision audit:** a seeded sample of 20 train matches per type is read, as evaluation
only. A type below 0.9 precision has its pattern revised, and the sample is redrawn with
a new seed.

**Attributes.**
* Polarity, modality and subject come from ADJ109's cue rules (`facts/cues.py`, unchanged).
* History becomes `Past`, and family history `FamilyHistory`.
* Another person's mention gets an `about_subject` edge to an `Entity(other_person)`.

**Edges.** Each edge is written only when its cue bytes are found, and it cites them as
`extracted`. G0 writes no `inferred` semantic edge.

| `rel` | Rule (within one sentence) |
|---|---|
| `result_of` | a `result_value` Quantity after the nearest preceding test mention. Only connector bytes may come between them: whitespace, `:`, `=`, `of`, `was`, `is`, `level`, `value`, a test subtype. |
| `limit_of` | a Quantity introduced by `ref`, `reference`, `normal`, `nl`, `range`, `<` or `upper limit`, inside brackets or right after a result Quantity, points to that result |
| `finding_of` | a finding after an `ecg`, `echo`, `cardiac_mri` or `biopsy` mention, joined by `showed`, `revealed`, `with`, `consistent with`, `demonstrated` or `:` |
| `qualifies` | an `elevated_word` within 3 tokens of a `troponin_test` |
| `excludes` | a test or `normal_result`, then `no`, `without` or `negative for`, then an alternative |
| `dose_of` | "dose 2", "second dose" or "2nd dose" next to a `vaccine_dose` mention |
| `about_subject` | ADJ109's subject cue (above) |

`at_time` is left for a later version: the rulebook (6.4a) does not read time yet.

**The age band.** It is read from `AGE_YRS`: under 12 is `under_12`, 12 or over is
`twelve_plus`, and a missing age is `unknown`. Its provenance is the CSV field.

**Outputs and gates.**
* Per-report graphs go through `open_private` and are never committed.
* `results/g0_train.json` holds counts only:
  * mentions per type;
  * edges per relation;
  * the V0–V10 pass rate;
  * structural bytes;
  * the rulebook's output distribution on train;
  * cut counts.
* G0 is frozen when all of these hold:
  1. every graph verifies (100%);
  2. every type passes the precision audit;
  3. the counts are committed.

  Only then is dev read.

**Python first, then Rust.** G0 is written in Python first, because lexicon work
iterates quickly on train. Once frozen it is ported to the Rust crate, as PG-3 was. An
equivalence check over every train and dev graph must agree byte for byte, and the Rust
builder becomes the one that ships.

## 6. The rulebook

### 6.1 Inputs and outputs

* **Input:** the verified graph, lowered to `node/6`, `value/3` and `edge/6`
  (ADJ-PROVENANCE-GRAPH 6).
* **Output, myocarditis:** `confirmed`, `probable`, `subclinical_confirmed`,
  `subclinical_probable`, `not_a_case` or `insufficient(reason)` (6.2).
* **Output, pericarditis:** `case`, `not_a_case` or `insufficient(reason)`.
* **Myopericarditis:** reported when both meet.

### 6.2 Transcription (paraphrased; checked against MMWR Table 1, see 6.5)

The definitions are Table 1 of the MMWR report (2.4), with its footnotes. The
paraphrase below was checked clause by clause against that table on 2026-12-18. The
corrections are listed in 6.5.

**Acute myocarditis, probable:**

* **Symptoms.** ≥ 1 new or worsening:
  * chest pain, pressure or discomfort;
  * dyspnea, shortness of breath, or pain with breathing;
  * palpitations;
  * syncope.

  **Or**, for infants and children aged < 12 years, ≥ 2 of: irritability, vomiting,
  poor feeding, tachypnea, lethargy.
* **And** ≥ 1 new finding:
  * troponin above the upper limit of normal (any type of troponin);
  * abnormal ECG or rhythm-monitoring findings consistent with myocarditis, meaning
    ≥ 1 of:
    * ST-segment or T-wave abnormalities;
    * paroxysmal or sustained atrial, supraventricular or ventricular arrhythmias;
    * AV nodal conduction delays or intraventricular conduction defects;
  * abnormal cardiac function or wall-motion abnormalities on echocardiogram;
  * cardiac MRI findings consistent with myocarditis (original or revised Lake Louise
    criteria).
* **And** no other identifiable cause of the symptoms and findings.

**Acute myocarditis, confirmed:**

* the same symptoms (including the child alternative);
* **and** ≥ 1 new finding of:
  * histopathologic confirmation of myocarditis (Dallas criteria); or
  * cardiac MRI findings consistent with myocarditis **in the presence of** troponin
    above the upper limit of normal;
* **and** no other identifiable cause of the symptoms and findings.

**Footnotes that become rules:**

* **Subclinical.** A person who lacks the listed symptoms but meets the other criteria
  may be classified as **subclinical** myocarditis, probable or confirmed.
* **Autopsy.** An autopsy case may be classified as confirmed on histopathology alone, if
  there is no other identifiable cause.

**Acute pericarditis:** ≥ 2 new or worsening of:

* acute chest pain. It is typically worse lying down, on deep inspiration or with
  cough, and relieved by sitting up or leaning forward, but other types of chest pain
  can occur. **The pain's character is not required.**
* a pericardial rub on exam;
* new ST elevation or PR depression on EKG;
* a new or worsening pericardial effusion on echocardiogram or MRI.

**Myopericarditis:** may be used for patients who meet the criteria for both.

**Outputs, revised accordingly:**

* myocarditis: `confirmed`, `probable`, `subclinical_confirmed`, `subclinical_probable`,
  `not_a_case` or `insufficient(reason)`;
* pericarditis: as in 6.1.

### 6.3 Points that need clinicians' policy (defaults stated; clinicians decide)

These are where a definition meets real narratives. Each is a named, versioned rule.
The default holds until the clinicians change it, and every change is logged with its
blast radius (11).

| Point | Default | Typed abstention when undecidable |
|---|---|---|
| **Troponin with no stated limit** | "Above the limit" needs one of: a stated reference limit and a solver-proved comparison in the same dimension; or a narrative `elevated_word` qualifying the test. A bare number is not enough. | `insufficient(troponin_limit_unknown)` |
| **Assay-specific default limits** | none. A table of default limits by assay is a clinician decision, added as cited facts if they choose. | — |
| **"No other identifiable cause"** | met unless an affirmed, patient-subject alternative cause is documented. The derivation states "no alternative cause documented", so the reader sees it is absence, not exclusion. | `insufficient(alternative_cause_uncertain)` when an alternative is mentioned as uncertain |
| **ECG "consistent with" myocarditis** | the three groups in 6.2, as typed in 5.1 | `insufficient(finding_unclear)` for an `untyped` mention attached to an ECG |
| **MRI "consistent with" myocarditis** | the narrative's own statement that the MRI is consistent with myocarditis or meets Lake Louise criteria; a bare LGE or edema mention does not count until the clinicians decide | `insufficient(mri_unclear)` |
| **Onset window** | the definitions have none. Time from dose to onset is computed when both dates are cited and is reported. A window filter (primary: 0–7 days) is a separate, labelled analysis, never part of the grade. | — |

### 6.4 Verification and two implementations

* **The transcription check.** Every clause of 6.2 is checked against the published
  table, and every divergence is fixed and listed (6.5). This gate passed on
  2026-12-18. It is re-run if the table is ever re-read or the rules change.
* **Two implementations.** As in ADJ109 5.3 and ADJ108 5.4, the rules are written in
  Adj-Lang (`rulebook/myocarditis.adj`, using `adj-constraint-solver` for comparisons and
  dates) and as a Python reference.
* **The equivalence test** enumerates bounded graphs (up to 4 findings, 2 values and
  2 dates per report) and requires identical outputs and derivations. A negative
  control (one rule broken on purpose) must fail it.

### 6.4a The rules as implemented (phase 1b)

Both implementations read the same inputs and derive the same facts. The Python
reference is `rulebook/myocarditis.py`, and the Adj-Lang version is
`rulebook/myocarditis.adj`.

**Inputs.**

* `node/6` and `edge/6` of the verified graph.
* `age_band(C, B)`, with `B` one of `under_12`, `twelve_plus` or `unknown`. The builder
  derives it from the structured `AGE_YRS` field.
* `cmp(C, A, B, R)`, written by the **comparison stage** (`rulebook/compare.py`).

**The comparison stage.** For every `limit_of` edge from a reference `Quantity` `L` to a
result `Quantity` `Q`, the stage compares the two values. It does so only when both have
the same unit, using exact decimal arithmetic, and writes `R` as `gt`, `eq` or `lt`.
Values in different units get no `cmp` fact, so the comparison is refused rather than
guessed.

The stage exists because Adj-Lang rule bodies cannot compare numbers yet (issue
adhithyan15/coding-adventures#21937). When they can, the comparison moves into the
rulebook. Every derivation that uses a `cmp` fact names it.

**A mention counts** when it is affirmed, its modality is `Present`, and it has no
`about_subject` edge to an `other_person` Entity. Uncertain, denied, historical and
family-history mentions never count.

| Derived fact | Holds when |
|---|---|
| `symptomatic` | a counting `chest_pain`, `chest_pressure`, `dyspnea`, `pleuritic_pain`, `palpitations` or `syncope`; **or** `age_band under_12` and counting mentions of ≥ 2 *different* types among `irritability`, `vomiting`, `poor_feeding`, `tachypnea`, `lethargy` |
| `trop_above` | a counting `troponin_test` with a `result_of` value `Q`, a `limit_of` reference `L` on `Q`, and `cmp(Q, L, gt)`; **or** a counting `troponin_test` qualified (`qualifies`) by a counting `elevated_word` |
| `trop_unknown` | a counting `troponin_test` with a `result_of` value that has no `limit_of` reference, and that is not qualified by a counting `elevated_word` |
| `ecg_myo` | a counting `st_elevation`, `st_t_abnormality`, `arrhythmia` or `conduction_delay` |
| `echo_abn` | a counting `reduced_function` or `wall_motion_abnormality` |
| `mri_myo` | a counting `mri_consistent` |
| `mri_unclear` | a counting `lge` or `myocardial_edema`, and no counting `mri_consistent` |
| `ecg_unclear` | an `untyped` mention with a `finding_of` edge to an `ecg` node |
| `histology` | a counting `histology_myocarditis` |
| `autopsy` | a counting `autopsy` |
| `alternative` | a counting alternative-cause mention (5.1) |
| `alternative_uncertain` | an uncertain, `Present`, non-other-subject alternative-cause mention, with no counting one |
| `probable_finding` | `trop_above`, `ecg_myo`, `echo_abn` or `mri_myo` |
| `confirmed_finding` | `histology`; or `mri_myo` and `trop_above` |

**Myocarditis output.** The first matching line wins.

| # | Condition | Output |
|---|---|---|
| 1 | `alternative` | `not_a_case` (another cause is documented) |
| 2 | a case would follow (row 3, 4 or 5 would match) and `alternative_uncertain` | `insufficient(alternative_cause_uncertain)` |
| 3 | `confirmed_finding`, and `symptomatic` or (`autopsy` and `histology`) | `confirmed` |
| 4 | `confirmed_finding` | `subclinical_confirmed` |
| 5 | `probable_finding` | `probable` if `symptomatic`, else `subclinical_probable` |
| 6 | `trop_unknown` | `insufficient(troponin_limit_unknown)` |
| 7 | `ecg_unclear` | `insufficient(finding_unclear)` |
| 8 | `mri_unclear` | `insufficient(mri_unclear)` |
| 9 | otherwise | `not_a_case` |

Typed abstention happens only where the missing piece could move the case across the
case / not-a-case line. When a report is already probable, a troponin with no stated
limit cannot make it *not* a case. It could only raise the grade to confirmed (with an
MRI). So the output stays `probable`, and the fact `upgrade_blocked(troponin_limit_unknown)`
is recorded beside it. This keeps the owner's bar: a report with full data never
abstains. The fact is recorded exactly when all of these hold:
* the output is `probable` or `subclinical_probable`;
* `trop_unknown` holds;
* `mri_myo` holds;
* `trop_above` does not hold.

In that state the limit alone decides between probable and confirmed.

**Pericarditis.** These are the distinct criteria:

* `chest`: a counting `chest_pain`, `chest_pressure` or `pleuritic_pain` (any acute
  chest pain, 6.5 #2);
* `rub`: a counting `pericardial_rub`;
* `ecg_peri`: a counting `st_elevation` or `pr_depression`;
* `effusion`: a counting `pericardial_effusion`.

The output is `case` when ≥ 2 distinct criteria are met, and `not_a_case` otherwise.
Table 1 has no "other cause" clause for pericarditis, so the rulebook adds none.

**Myopericarditis** is reported when the myocarditis output is a case (confirmed,
probable or either subclinical grade) and pericarditis is a `case`.

**Derivation.** Each output carries its support: the derived facts above, each with the
node ids, edge ids and `cmp` facts that made it true. The equivalence test compares the
outputs and the supporting facts.

**The equivalence enumeration.** The two implementations are compared on these suites:

| Suite | Content |
|---|---|
| singles | every mention type × polarity × modality (`Present`, `Past`, `FamilyHistory`) × subject, under each age band |
| troponin | every troponin structure: no value, a value only, a value with a limit in each `cmp` outcome, a limit in another unit, a qualifier, and the qualifier denied |
| pairs and triples | seeded random sets of up to 4 mentions plus a troponin structure and an age band |

A negative control (the rulebook with `pleuritic_pain` removed from the pericarditis
chest criterion) must produce mismatches.

**Result** (`results/rulebook_equivalence.json`; real `adjrun`):

| Suite | Cases | Mismatches | Control mismatches |
|---|---|---|---|
| singles | 2,646 | 0 | 3 |
| troponin | 360 | 0 | 0 |
| random | 20,000 | 0 | 601 |

Every one of the nine myocarditis outputs occurs in the suites. The rarest are
`confirmed` (74 cases) and `insufficient(alternative_cause_uncertain)` (119 cases).

### 6.5 What the check against the published table changed

The phase-0 paraphrase was written from memory. Against MMWR Table 1:

| # | Phase-0 paraphrase | Published table | Effect on the rulebook |
|---|---|---|---|
| 1 | "in children, also the listed nonspecific symptoms" | infants and children **< 12 years** may **instead** have **≥ 2** of irritability, vomiting, poor feeding, tachypnea, lethargy | an age test from the structured `AGE_YRS` field, and a count of ≥ 2; one nonspecific symptom is not enough |
| 2 | pericarditis: "acute chest pain of the pericardial type" | **acute chest pain**; the pericardial character is typical, not required | any acute chest pain counts toward pericarditis; the character is recorded but not tested |
| 3 | (missing) | the subclinical category for people without the symptoms | two new outputs, `subclinical_probable` and `subclinical_confirmed` |
| 4 | (missing) | autopsy cases confirmed on histopathology alone | an autopsy route to `confirmed` |
| 5 | "ECG findings consistent with myocarditis" | three named groups of ECG or rhythm findings (6.2) | the finding vocabulary is split to match (5.1) |
| 6 | "cardiac MRI findings consistent with myocarditis" | the original **or** revised Lake Louise criteria | the narrative's own statement ("consistent with myocarditis", "meets Lake Louise criteria") counts; whether a bare LGE or edema finding counts is a clinician policy point (6.3) |
| 7 | "no other identifiable cause" | "no other identifiable cause **of the symptoms and findings**" | wording only; the 6.3 default is unchanged |

The report also supports the 6.3 onset window. CDC's reporting rates used onset within
7 days after dose 2, and 92% of the cases that met the definitions had onset within
7 days. The window remains a separate, labelled analysis filter.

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
