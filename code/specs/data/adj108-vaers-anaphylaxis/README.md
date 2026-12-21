# ADJ108 — Brighton anaphylaxis from VAERS narratives: cited facts, CPU reasoning

Status: **phase 0 (this spec).** No code, no labels and no model run exist yet. The 2019
feasibility counts in section 3 were computed locally; only the counts are recorded here.

## 1. Why this experiment

ADJ107 showed the first half of the stack on real, messy text. A small CPU model reads a
VAERS narrative and extracts one fact (time to onset) with the bytes that state it. It
abstains when the text does not say, and on test it met the owner's bar where local
open-weights LLMs did not (ADJ107 README 17, 17.1).

One fact is not clinical reasoning. This experiment adds the second half, on the same
kind of text:

```
narrative (messy, human-written)
    │  extractor: small CPU model, byte provenance, typed abstention        (neural, recorded)
    ▼
findings: closed vocabulary, each with its byte span and a status
    │  verifier gate: span checks, vocabulary checks                        (deterministic)
    ▼
rulebook: the Brighton Collaboration anaphylaxis case definition            (deterministic, CPU)
    │
    ▼
level of diagnostic certainty + a derivation tree whose every leaf is a cited byte span
```

All of it runs on a CPU. Only the extractor is learned. Everything after it is
deterministic and replayable bit for bit. A reviewer can re-run the rulebook on the
recorded findings, or re-derive each finding from the bytes it cites.

### 1.1 Why Brighton anaphylaxis

* **It is real clinical reasoning.** The Brighton definition grades certainty from major
  and minor criteria across organ systems (skin and mucosa, respiratory, cardiovascular,
  gastrointestinal, laboratory). It also needs sudden onset with rapid progression. Several
  facts are combined by explicit rules, which is what clinicians do when they review a
  case.
* **There is a precedent for the exact task.** Public-health physicians have graded VAERS
  anaphylaxis reports by hand against Brighton levels in published vaccine-safety reviews.
  This experiment asks whether a CPU pipeline can do the same grading with every step
  cited, and whether clinicians agree with it.
* **The data exists.** See section 3.
* **The reasoning is checkable.** Given the same findings, two independent implementations
  of the rulebook must give the same level (section 5.4). Given gold findings, the rulebook
  alone can be compared with clinicians (the Oracle arm, section 7). That separates "read
  the text wrong" from "reasoned wrong".

### 1.2 The question

Can a small, provenance-aware CPU extractor plus a deterministic rulebook assign Brighton
levels to VAERS reports so that clinicians agree with it about as well as they agree with
each other? Can every level be traced to the narrative bytes it rests on, and can the
pipeline abstain (typed: "insufficient evidence") instead of guessing? How does that
compare with local open-weights LLMs asked for the level directly, and with LLMs that
extract the findings for our rulebook?

### 1.3 What this experiment does not claim

* **No causality claim.** VAERS reports are unverified. A Brighton level grades whether
  the *described event* meets a case definition, not whether a vaccine caused it.
* **No safety, incidence or rate claim.**
* **Not a diagnostic device.** Brighton levels are a surveillance tool for comparing case
  reports, not bedside diagnosis.
* **The 2019 counts are small** (section 3). Claims are per-report agreement figures with
  confidence intervals, not population estimates.

## 2. Data, terms and privacy

### 2.1 Source and acquisition

The VAERS public data sets, as in ADJ107 2.1 and 2.2, apply unchanged:

* the owner downloads each yearly zip by hand;
* code never fetches VAERS data;
* each zip is pinned by sha256 in `data/MANIFEST.json`.

2019 is the same file ADJ107 pins (`76a3690e...`). Later years are added only as the owner
supplies them.

### 2.2 MedDRA (a gate, carried from ADJ107 2.3)

VAERS codes symptoms with MedDRA terms, which are licensed. ADJ107 used none, and this
experiment is the first that would. So:

* **Until the owner clears MedDRA use**, nothing here depends on coded terms:
  * the screen is the narrative-only screen S-text (4.1);
  * silver finding labels come only from the narrative lexicon (6.1).
* **Once cleared** (for example through an academic collaborator's subscription, or after
  checking MSSO's terms), coded terms may be used as local match keys:
  * for the coded screen S-coded;
  * as report-level silver labels;
  * as the C-coded arm (7).
* **In every case**, no term list, hierarchy or per-term count is committed. Committed
  outputs carry aggregate counts only.

The section 3 counts used coded terms as local match keys once, to size the work. Only
totals are recorded.

### 2.3 Privacy and commits

ADJ107 2.4 applies unchanged. Never committed: narrative text or quotes, `VAERS_ID`s,
per-report labels, grades, findings or predictions. Clinician grading sheets (9) live only
on the graders' and owner's machines. Results are counts, rates, intervals and digests.

### 2.4 The case definition's text

The Brighton definition is a published paper. The rulebook implements its **logic** as
code and cites the source. It does not reproduce the paper's wording. The working
transcription in 5.2 is paraphrased. Before the rulebook freezes, it is checked against
the published definition (5.3).

## 3. Feasibility (2019, computed locally; counts only)

| Set | Reports | With NUMDAYS = 0 |
|---|---:|---:|
| Coded anaphylaxis (any of four anaphylaxis or anaphylactoid terms) | 124 | 68 |
| Skin term AND respiratory or cardiovascular term | 552 | 371 |
| Union screen (coded, or skin + resp/CV with NUMDAYS 0) | 462 | n/a |

* **The coded set.** Median narrative 1,003 bytes. ER visit 55, hospitalised 17,
  life-threatening 18, died 13.
* **The union screen** (median 442 bytes). Narratives mention:

  | Phrase | Reports |
  |---|---:|
  | "hives" | 109 |
  | "swell" | 144 |
  | "minutes" | 104 |
  | "wheez" | 59 |
  | "epinephrine" | 48 |
  | "blood pressure" | 24 |
  | "stridor" | 8 |
  | "tryptase" | 7 |

**What this means.** One year gives a few hundred candidate reports. That is enough for a
clinician-graded set of 150-250 and a development set, but not for training a model on
Brighton levels directly. That is the point of the design: the extractor learns
*findings*, which recur across thousands of reports outside the screen (hives, swelling,
wheeze), and the rulebook needs no training at all. More years multiply the candidates.
The 2020-21 data hold thousands of anaphylaxis reports (11, phase 6).

## 4. Population and splits

### 4.1 Screens

* **S-text (always available).** A report passes if its narrative mentions at least one
  skin or mucosal finding and at least one respiratory, cardiovascular or GI finding. The
  match uses the phase-1 lexicon (6.1), mined from real narratives outside the dev and test
  groups. Or it passes if the narrative names anaphylaxis or an anaphylactic reaction.
* **S-coded (only after the 2.2 gate).** Coded anaphylaxis terms, or a coded skin term plus
  a coded respiratory or cardiovascular term.
* **Population.** The union of the screens in force. Both screens are fixed in phase 1,
  before any grading. Their recall against the clinician-graded cases is reported (a
  screen that drops real cases is a finding, not a hidden loss).

### 4.2 Splits

* **The split is ADJ107's 2019 group split**, unchanged (ADJ107 5.1-5.2): near-duplicate
  narratives are grouped before splitting. So no ADJ107 test report becomes an ADJ108
  training report, and vice versa.
* **Train-split reports** are used only for lexicon mining and extractor training, and are
  never graded.
* **Dev reports in the population** are used for development.
* **Test reports in the population** are graded by clinicians (9) and touched by the
  pipeline once, after the freeze (10).
* **Year hold-out.** Once the owner supplies 2020, its population is a second test set,
  graded the same way (phase 6).

## 5. The rulebook

### 5.1 Inputs

A **finding** is `(criterion, status, span)`:

* `criterion` is from the closed vocabulary below;
* `status` is one of `present`, `absent` (explicitly negated: "no hives") or `uncertain`
  ("possible wheeze");
* `span` is a byte range of the narrative.

Two report-level facts are also findings with spans: `onset_minutes` (an interval, from an
extended ADJ107 grammar that reads minutes and hours) and `progression`. Only `present`
findings with valid spans count toward a criterion. `uncertain` findings are carried into
the derivation tree so a reviewer sees them, but they never satisfy a criterion.

### 5.2 Working transcription (paraphrased; verified before freeze, 5.3)

**Major criteria**

| System | Criterion ids |
|---|---|
| Dermatologic / mucosal | `derm.generalized_urticaria_or_erythema`, `derm.angioedema` (generalised or localised, not hereditary), `derm.generalized_pruritus_with_rash` |
| Cardiovascular | `cv.measured_hypotension`, `cv.uncompensated_shock` (at least 3 of: tachycardia, capillary refill > 3 s, reduced central pulse volume, reduced or lost consciousness) |
| Respiratory | `resp.bilateral_wheeze`, `resp.stridor`, `resp.upper_airway_swelling` (lip, tongue, throat, uvula or larynx), `resp.distress` (at least 2 of: tachypnoea, accessory-muscle use, recession, cyanosis, grunting) |

**Minor criteria**

| System | Criterion ids |
|---|---|
| Dermatologic / mucosal | `derm.generalized_pruritus_no_rash`, `derm.generalized_prickle`, `derm.injection_site_urticaria`, `derm.red_itchy_eyes` |
| Cardiovascular | `cv.reduced_peripheral_circulation` (at least 2 of: tachycardia, capillary refill > 3 s without hypotension, reduced consciousness) |
| Respiratory | `resp.persistent_dry_cough`, `resp.hoarse_voice`, `resp.difficulty_breathing_no_wheeze_stridor`, `resp.throat_closure_sensation`, `resp.sneezing_rhinorrhoea` |
| Gastrointestinal | `gi.diarrhoea`, `gi.abdominal_pain`, `gi.nausea`, `gi.vomiting` |
| Laboratory | `lab.tryptase_elevated` |

Composite criteria (shock, distress, reduced peripheral circulation) are derived inside
the rulebook from their component findings. The extractor reports components, never the
composite. So the counting rule is code that a reviewer can read.

**Levels**

Every level 1-3 needs sudden onset, rapid progression, and findings in at least two organ
systems.

| Level | Rule (working transcription) |
|---|---|
| 1 | at least 1 major dermatologic AND at least 1 major cardiovascular or major respiratory |
| 2 | at least 1 major cardiovascular AND at least 1 major respiratory; OR at least 1 major cardiovascular or respiratory AND at least 1 minor from a different system; OR at least 1 major dermatologic AND at least 1 minor cardiovascular or minor respiratory |
| 3 | at least 1 minor cardiovascular or minor respiratory AND minors from at least 2 different systems |
| 4 | reported as anaphylaxis, but the narrative lacks the evidence to meet levels 1-3 (**typed abstention**: insufficient evidence) |
| 5 | not a case: the evidence rules anaphylaxis out, or the event is something else |

The output is the **highest** level met (1 is highest certainty).

**The derivation tree** records:

* every criterion tested;
* the findings and spans that met it, or that it lacked;
* the onset and progression conditions with their spans;
* the level rule that fired.

A level with no tree is not an output.

### 5.3 Verifying the transcription (gate before the rulebook freezes)

5.2 is written from the published 2007 definition as Claude recalls it. That is not a
primary source. Before freeze:

1. The owner supplies the published definition (PDF), or allows its host, so it can be
   checked line by line. Discrepancies are fixed and listed in the CHANGELOG.
2. **A clinician co-author reviews the rulebook's criteria table and level rules** (9.1,
   task R). This is the second concrete clinician task.
3. The choice between the 2007 definition and later revisions is the clinicians' call. It
   is recorded with its reason before any grading. Graders use the same version the
   rulebook implements.

### 5.4 Two implementations, one truth table

The rulebook is written twice:

* in Adj-Lang (`rulebook/brighton.adj`), compiled and run by `adj-lang` and
  `logic-engine` on CPU, as in ADJ48;
* as a plain Python reference (`rulebook/brighton.py`).

A test enumerates **every** combination of criterion presence. The space is bounded because
criteria matter only through per-system major/minor counts, so equivalence classes are
enumerated exhaustively. It requires the two implementations to give the same level and
the same fired rule. Negative controls (a deliberately mis-transcribed rule) must make
the test fail.

## 6. Labels

### 6.1 Lexicon and silver findings (training)

* **The finding lexicon** is mined from train-split narratives, as ADJ106 and ADJ107 mined
  phrase banks from real text. For each criterion it records surface patterns
  ("hives all over", "lips swelled", "BP 70/40"), with negation and uncertainty cues.
* **Silver findings** are lexicon matches. Strong silver is a match that agrees with a
  coded term of the same report, and only after the 2.2 gate. The silver precision is
  measured on a sampled audit before training, as ADJ107 4.4 did. If precision is below
  the pre-registered gate (phase 1 fixes the number), the silver is not used.
* **Who writes what.** Claude writes no training text and no training labels by hand.
  Labels come from real text plus deterministic code.

### 6.2 Gold (evaluation only)

* **Test gold:** clinician grading (9). For each report: the Brighton level, the findings
  the grader relied on (highlighted spans), and a free-text note kept locally.
* **Dev reference (provisional, development only).** Before clinicians join, Claude reads
  dev reports and records provisional levels and findings, as it adjudicated ADJ107's
  wrongs.
  * These are marked provisional.
  * They are never used for training, threshold selection on test, or any reported test
    number.
  * They are replaced by clinician dev grades if graders have time.

## 7. Arms

| Arm | Facts from | Level from | Learned part |
|---|---|---|---|
| **A** | small CPU extractor (ADJ107 arm-A architecture, finding tags) + verifier gate | rulebook | extractor |
| A0 | lexicon (6.1) + gate, no model | rulebook | none |
| B-direct (Qwen3-8B, Phi-4-mini) | n/a | the LLM, given the criteria in the prompt; must quote its evidence | LLM |
| B-facts (same LLMs) | the LLM extracts findings as JSON (closed vocabulary, quotes) + gate | rulebook | LLM |
| C-coded (after 2.2) | coded terms mapped to criteria (no narrative) | rulebook | none |
| Oracle | clinician-highlighted findings (test gold) | rulebook | none |

* **B-facts against A** isolates the extractor: the same rulebook, different fact readers.
* **B-direct against B-facts** tests whether handing the reasoning to rules helps an LLM.
* **Oracle** measures the rulebook and the transcription on their own.

LLM arms run locally (llama.cpp, pinned GGUFs, greedy, frozen prompts), as in ADJ107.

## 8. Metrics

Reported on dev during development and once on test:

* **Case detection.** Levels 1-3 against 4-5: sensitivity, PPV and F1 against clinician
  gold, with Wilson intervals.
* **Level agreement.** Exact agreement and quadratic-weighted kappa against each grader
  and against the consensus. Next to them: **inter-grader kappa** (the ceiling).
* **Abstention under the owner's bar.**
  * Applies where graders mark a report as gradable from the narrative (levels 1-3 or 5).
  * An arm that answers level 4 there has abstained wrongly.
  * Bar: at most 2% wrong abstentions and at most 2% wrong levels on gradable reports.
* **Defensibility.**
  * The share of levels whose derivation leaves all pass the byte check.
  * The share of LLM quotes that are verbatim.
  * Rulebook replay identity (A, A0, B-facts, C-coded, Oracle) and LLM replay identity.
* **Where errors come from** (A and B-facts). For each wrong level: was a finding missed, a
  finding wrong, or the rule? The tree makes this mechanical.
* **Compute.** Seconds per report and peak memory per arm, on stated cores.

## 9. The clinician collaboration

### 9.1 Tasks

* **Task R (rulebook review, about 1-2 hours).** Check 5.2 and the code-generated
  plain-language rendering of the rule tree against the published definition. Choose the
  definition version.
* **Task G (grading, about 6-8 hours per grader).**
  * Grade 150-250 screened test reports, plus a dev subset if time allows.
  * For each report, assign a Brighton level and highlight the spans relied on.
  * Two graders work independently. A third, or a discussion between the two, settles
    disagreements, and the consensus is recorded separately from each grader's own grade.
* **Calibration.** 20 practice reports from the train split, graded and discussed before
  the real set. They are excluded from all metrics.

### 9.2 Blinding

* Graders never see any arm's output, nor each other's grades before consensus.
* Report order is randomised per grader with a recorded seed.
* The grading sheet shows the narrative and the structured fields a clinician reviewer
  would normally have: age, sex, vaccine, onset interval, outcome flags.

### 9.3 The grading kit

* **Form.** A local static page (no network, no upload) that loads a sheet the owner
  generates from the pinned VAERS zip.
* **What the grader does.** The grader highlights spans and picks a level. The page writes
  a grades file the grader returns to the owner.
* **Requirements.** The page meets the repository's responsive and accessibility rules
  (PF02), because graders may use a tablet.
* **No hosted service.** Grades and narratives never pass through a hosted service.

### 9.4 Ethics and authorship

* **Ethics.** VAERS public data are de-identified and published for public use. Each
  grader checks their institution's rules on whether grading public de-identified reports
  needs an ethics determination; most institutions treat this as not human-subjects
  research, but that is the institution's call.
* **Authorship** follows ICMJE criteria. Grading plus rulebook review plus critical revision
  of the manuscript qualifies. Graders are named as such in the paper's contributions
  statement.

## 10. Freeze and the single test run

Same discipline as ADJ107 6.5:

* **Frozen at one commit:** the rulebook (both implementations), screens, lexicon,
  extractor weights (by digest), thresholds, LLM prompts and decoding.
* **Then, once:**
  1. the test population is run through every arm;
  2. the results are scored against clinician gold;
  3. replay is checked;
  4. the results are reported, including failures.
* Nothing is tuned after the test run.
* Clinician grades for test are collected **before** the freeze and sealed (sha256 recorded
  in the freeze commit), so nobody chooses an operating point knowing them.

## 11. Phases

| Phase | Content | Needs from the owner |
|---|---|---|
| 0 | this spec | review |
| 1 | builder: screens, population, onset-in-minutes grammar, lexicon mining, silver audit; rulebook in Python and Adj-Lang with the truth-table test | the published definition (5.3); MedDRA decision (2.2) |
| 2 | grading kit, calibration set, dev provisional reference, LLM prompts frozen on a pilot | clinicians recruited (task R, then G) |
| 3 | extractor training on CPU; A0, A, B-direct, B-facts on dev | none |
| 4 | test grading (sealed), freeze, single test run, write-up | graders' time |
| 5 | year hold-out (2020) | the 2020 zip |
| 6 | 2021 external comparison: pipeline-graded counts against levels published by public-health reviews of the same period, where those reviews give counts by level | the 2021 zip |

## 12. Expectations (stated before any phase-1 code)

* Oracle (gold findings + rulebook) matches consensus levels on at least 85% of reports.
  Disagreements are mostly onset and progression judgements, which are the least
  mechanical part of the definition.
* Inter-grader weighted kappa is 0.6-0.8, the usual range for case-definition grading.
* Arm A's case-detection F1 is within 0.1 of B-facts (Qwen), at a much lower compute
  cost, with 100% byte-valid derivations against the LLMs' below 95%.
* B-direct agrees with the consensus less often than B-facts does with the same model.
  Handing the counting to rules helps the LLM.
* Abstention (level 4) is where arms differ most. That is the owner's bar again, now on a
  reasoning task.

Failure on any of these is reported, not hidden.
