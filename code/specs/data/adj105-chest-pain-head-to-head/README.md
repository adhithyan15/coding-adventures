# ADJ105 phase 0 — frozen chest-pain case benchmark (and a disjoint training pool)

**Status: phase 0 complete and widened to 97 cases; no model arm has been run.** This directory pins the
data the later phases will use. It does not edit the ADJ48 rulebook.

## The question this data serves

ADJ105 is the first live head-to-head on real text for MYCIN-2026 (chest pain /
acute coronary syndrome): our own small provenance-aware pointer/copy extractor
feeding the ADJ48 29-clause rulebook, against open-weights models run locally on
CPU. The engine answers with cited evidence and abstains when unsure
(ADJ-LADDER §3 three-outcome scoring: correct / abstained / wrong). ADJ50 showed
the rulebook can be confidently wrong on a real case, which is why the test set is
real, post-cutoff and frozen.

## Files

| file | what |
|---|---|
| `MANIFEST.json` | frozen benchmark: per case ids, hashes, split, ground-truth labels with byte-range citations, presentation byte ranges, licence |
| `cases_open/<PMCID>.json` | presentation text + ground-truth excerpts, **only** for CC0/BY/BY-SA/BY-NC/BY-NC-SA cases |
| `decisions.json` | every curation judgment (LLM-authored), with the sentence indices that justify it |
| `exclusions.json`, `unadjudicated.json`, `STAGE_COUNTS.json` | what was dropped and why / what was never judged |
| `audit_report.json`, `audit_resolutions.json`, `audit_cuts.json` | independent leakage audit and its resolutions |
| `TRAIN_POOL.json`, `disjointness_report.json` | unlabelled training pool and the disjointness proof |
| `canon.py` | the one XML to UTF-8 canonicalization (defines what a byte offset means) |
| `fetch_cases.py` | `search`, `fetch`, `verify` (re-fetch and check every hash/range) |
| `curate.py` | `screen`, `view`, `build` (decisions to manifest) |
| `leakage_audit.py` | independent leakage audit |
| `train_pool.py` | builds the training pool and runs the disjointness checks |
| `candidates.json`, `bench_xml_hashes.json` | all 3,051 search candidates (ids/metadata) and sha256 of every fetched XML |
| `ruff.toml` | lint config (`ruff check --config ruff.toml .` passes) |
| `training/` | phase 1 training set built from the training pool only (card: `training/DATASET.md`; the template tier is whole sentences mined from CC BY / CC BY-SA pool reports, no hand-written prose) |
| `CHANGELOG.md` | changes to the benchmark directory and its training set |

## Protocol

1. **Candidate search (Europe PMC REST, `fetch_cases.py search`).** Open access,
   case report, `FIRST_PDATE >= 2026-07-01`, in five OR-clauses over title/abstract:
   chest pain/discomfort/tightness; MI/ACS/STEMI/NSTEMI/UA/MINOCA/Wellens/troponin;
   differentials (aortic dissection, PE, pericarditis, myocarditis, Takotsubo, SCAD,
   vasospasm, pneumothorax, Boerhaave, pneumomediastinum); dyspnea/epigastric
   pain/angina/coronary; ST elevation/ECG/ED/syncope. Requests are paced below
   2 per second with exponential back-off and a generic User-Agent.
2. **Pre-filter and fetch.** A title+abstract regex (chest-pain-type term or a
   named differential, plus "presented/admitted/emergency/..."; pediatric terms
   dropped) leaves 1,321 candidates; their full-text XML is fetched and hashed.
3. **Mechanical screen (`curate.py screen`).** Adult age if stated; a chest-pain
   equivalent complaint in the first four narrative sentences and in the
   title/abstract; at least five narrative sentences. 353 pass.
4. **LLM adjudication.** The curator (Claude) read cases in PMCID order and made
   every include/exclude call, ground-truth label and presentation cut. All of
   it is in `decisions.json`; none of it was done by script. Inclusion requires a
   definitive final diagnosis with a confirmatory basis that settles ACS yes/no.
   *ACS = STEMI, NSTEMI or unstable angina with an acute coronary basis (SCAD
   with infarction and left-main occlusion count; MINOCA, Kounis, embolic MI and
   "suspected" diagnoses were excluded as ambiguous).* `acs_basis` records
   whether ACS-no rests on an explicit exclusion (normal angiography etc.) or only
   on a confirmed alternative diagnosis (for example PE, esophageal rupture).
5. **Presentation / outcome split.** Sentence-index ranges (inclusive) from the
   canonical text, verbatim; a sentence may be truncated, verbatim, before a
   clause that names the diagnosis (`end_before`). Stored as byte ranges.
   Title and abstract are never part of a presentation.
6. **Independent leakage audit** (`leakage_audit.py`, shares no logic with
   curation beyond `canon.py`): see below.
7. **Freeze.** Deterministic split, then `MANIFEST.json`.

## Canonical text, ranges and the split

`canon.py` parses the JATS XML, emits `# title`, an `## Abstract` block, then body
sections (`##`, nested `###`), drops tables, figures, references and in-text
citation markers, collapses whitespace, NFC-normalizes and joins paragraphs with
`\n`. Offsets are UTF-8 byte offsets into that text; the manifest stores the
sha256 of the XML bytes, of the canonical text and of each presentation. A
range list is joined with one space.

Split: `dev` if `int(sha256(PMCID)[:8],16) % 100 < 30`, else `test`. It depends on
the identifier only. **Only dev may be inspected by the later correction loop.**

## Counts at each stage

| stage | n |
|---|---|
| Europe PMC unique candidates (open access case reports, first published >= 2026-07-01) | 3,051 |
| title/abstract strict pre-filter (fetch list) | 1,321 |
| XML fetched and hashed | 1,320 |
| fetch list entries with no retrievable full text (HTTP 404, or 5xx after every retry) | 1 |
| pass the mechanical screen (adult, chest-type complaint early, >= 5 narrative sentences) | 579 |
| adjudicated by the curator (every screen-passer has a decision) | 579 |
| of which read at case level (included, or excluded with a case-specific reason) | 200 |
| of which bulk-excluded by a logged rule (off-scope title, no chest-pain term in the opening, or title and opening sentences read) | 379 |
| **included in the frozen benchmark** | **97** |
| excluded at curation (each with a recorded reason) | 482 |
| screen-pass but never adjudicated | 0 |

The first freeze (38 cases, manifest `05100f40...`) was **widened** before any arm
ran: the remaining fetch-list candidates were downloaded, every screen-passer received
a decision (case-level review ordered by likely relevance, then PMCID within each group, not a strict global PMCID sweep), and the 38 earlier decisions and split assignments
were kept unchanged. The inclusion bar was not lowered. The 80-case target is
met (97 included). Bulk exclusions are a weaker form of adjudication than a
full read: they are listed with `triage_class` in `decisions.json`, and a reviewer who suspects missed cases should start there.
Fetch-list entries that could not be retrieved are in `unadjudicated.json`.

### ACS balance

| split | ACS yes | ACS no | total |
|---|---|---|---|
| dev | 7 | 30 | 37 |
| test | 19 | 41 | 60 |
| all | 26 | 71 | 97 |

The ACS-no cases are mimics (Takotsubo, aortic dissection, pneumothorax and
pneumomediastinum, esophageal injury, pericarditis and myocarditis, tumours and
other structural disease, PE and similar). Per-split ACS rates are an accident of
hashing, not a design choice.

### Licences

cc by 56, cc by-nc-nd 33, cc by-nc 7, cc by-nc-sa 1. Text and
excerpts are committed for the 64 BY/BY-NC/BY-NC-SA cases (`cases_open/`); the 33
NC-ND cases carry identifiers, hashes and byte ranges only, and
`python3 fetch_cases.py verify` re-fetches and checks them (all 33 were
verified for this freeze: `fetch_cases.py verify --only <33 ND ids>` printed `33/33 verified`; xml hash, canonical hash and every byte range matched). No case here has an unknown licence.

## Contamination argument

Only records whose Europe PMC `FIRST_PDATE` is on or after **2026-07-01** are
collected. First-public date cannot be moved by a later edit. **Assumption
(unverified, recorded as such):** the frontier models' training cutoffs precede
2026-07-01; the curating model's own knowledge cutoff is June 2026. A paper first
public after the cutoff cannot be in pre-training data, though a preprint or a
case later written up from older records could in principle be known; we did not
search for preprint twins of benchmark cases. Anyone tightening the claim should
check each model's stated cutoff against this date.

The training pool uses the opposite window (first published 2015-01-01 to
2026-06-30), so time alone separates the two sets, and the checks below make the
separation explicit.

## Leakage audit

The arms see only the presentation text. The audit re-derives everything from
the XML and the manifest's byte ranges and checks: integrity hashes; that no
presentation byte lies in the title or abstract; ACS/diagnosis vocabulary and the
case's own final-diagnosis words (`dx`); later tests, treatments and wording such
as "underwent", "angiography", "diagnosis of" (`later`); outcome words such as
"discharged", "autopsy", "follow-up" (`outcome`); and 8-word shingle overlap with
title+abstract (`abstract`). Every title and abstract names the diagnosis, which is
why the arms must never see them.

Result: **9 real leaks were found across the two audit runs and fixed by cutting; the
final run has 212 flags, all waived with a recorded reason and zero unresolved.**

* Cuts (`audit_cuts.json`): "supporting the diagnosis of AMI" (PMC13462042);
  "a pattern concerning for ... left main thrombotic occlusion" (PMC13420605);
  "features classically associated with acute LMCA occlusion" and "early pre-peak
  phase of troponin kinetics" (PMC13388398); "serial high-sensitivity troponins
  were within normal" (PMC13379859); later serial D-dimer values (PMC13481195). Widening pass added three more: "suspected
  Boerhaave syndrome" (PMC13744165), "a highly convincing proximal LAD infarction
  phenotype" (PMC13749827) and the pre-ablation "no luminal stenosis" CTA sentence
  (PMC13562387).
* Waivers (`audit_resolutions.json`, all LLM judgments a human should re-read):
  past/negated history ("no history of myocardial infarction", prior NSTEMI),
  prehospital self-medication, history procedures, anatomical lead names,
  exam findings (subcutaneous emphysema) and abstract-shingle overlaps that
  contain no diagnosis words.

Known gap: regex audits miss paraphrase. A presentation can still be
*suggestive* (for example a history clause or an ECG phrasing) without naming the
diagnosis; a human should skim `cases_open/*.json`.

## Training pool and disjointness

Same clinical scope (the same search clauses and pre-filter, run over
2015-01-01 to 2026-06-30), unlabelled, built by `train_pool.py`. Only
`TRAIN_POOL.json` is committed: PMCID, DOI, PMID, date, licence, XML sha256,
canonical-text sha256 (same `canon.py`) and byte length. The XML (25 MB) lives in
scratch and is re-fetchable with `fetch_cases.py fetch`.

* **543 training records** (target 500-2000; 359 cc by, 67 cc by-nc, 108
  cc by-nc-nd, 8 cc by-nc-sa, 1 cc by-sa). 1,444 candidates passed the training
  pre-filter, 544 had been fetched when the fetch was stopped (EBI latency), so
  the pool is a PMCID-ordered prefix, not a random sample. Dates: 2023 (8), 2024
  (83), 2025 (447), 2026 to 2026-01-08 (5): the search ranking favours recent
  papers, so the pool is skewed to 2025.
* **Disjointness (`disjointness_report.json`)**: against all 3,051 benchmark
  search candidates (not only the included, since an excluded case must not be
  trained on either): PMCID intersection 0, DOI intersection 0, PMID intersection
  0; training max date 2026-01-08 < benchmark min date 2026-07-01. Near-duplicate
  screen (title token-Jaccard >= 0.80, or >= 0.50 with difflib ratio >= 0.90;
  abstract 5-word-shingle Jaccard >= 0.50) found **one** pair: PMC12591343 (2025)
  has a title identical to benchmark candidate PMC13476016 (a re-publication or
  companion record); the training record was **dropped**. No erratum was found.
* Training rows carry no labels; a later phase labels them. They may be
  inspected freely; the benchmark `test` split may not.

## Frozen artifacts and hashes

* Manifest sha256: `c33089736937525aa36081a6d313b187bde606d7f556999bd01877f07af7aae7` (hash of the committed
  `MANIFEST.json`; it does not contain its own hash). **This is the widened freeze (97 cases).** Re-pinned 2026-12-25; the frozen bytes were `b758d1e90e7254d91880b35245784284acf04fe0764080956b9e5df3d30152bd`, see [Syntax rewrite](#syntax-rewrite-2026-12-25) below.
* Superseded manifest sha256: `05100f40f6298c29e163336ee0486097e07df3996be90ad6fffb4f5d66411fd9` (38-case first freeze), **superseded (pre-widening), no arm had run**.
* **Scored fields:** ACS yes/no at first assessment; `final_dx` text is kept for error analysis only. `disposition` is recorded metadata, **not scored (degenerate in case reports)**; each case carries `disposition_scored: false`.
* Frozen pre-test rulebook: `code/specs/data/adj48/rulebook.adj`, sha256
  `bfcff5fd8576a671b56a11dd4246c18db63dc4ff0f2da84d55d355f950a89154` (also in the manifest). Re-pinned 2026-12-25 after a syntax-only rewrite; the frozen bytes were
  `d5fa760fccef9aef12cf7a1fc8469da43821328054b513e32fe02fc531af97c6`, see [Syntax rewrite](#syntax-rewrite-2026-12-25) below.

## Known limitations

* **Publication bias:** case reports are unusual cases by nature, often atypical
  or diagnostically difficult; the benchmark is not an ED population. ACS
  prevalence and mimic mix are not epidemiologically representative.
* **Disposition is degenerate and not scored:** every case has `admit_workup` or a
  documented outpatient follow-up; the reports never describe a patient who should
  have been safely discharged at first assessment, so the field cannot
  discriminate. It is recorded as metadata only ("not scored (degenerate in case
  reports)"). Safe-discharge cases need a different source (for example
  chest-pain-unit cohorts).
* **Modest n, few atypical cases:** 97 cases (dev 37 / test 60; ACS yes
  26); confidence intervals will still be wide, especially on the dev split
  (ACS yes 7). Atypical presentations flagged: PMC13453318, PMC13698950. Several cases are
  thin (three or four presentation sentences).
* **Presentation cuts are sentence granular** (plus verbatim truncations), so a
  few cases lose the initial troponin or ECG because it shares a sentence with an
  interpretation; some include early point-of-care echo or labs the report
  places at first assessment.
* **English only**, open access only, Europe PMC only; non-ND/NC licence classes
  as above.
* **LLM-assisted curation:** every inclusion, label, citation and cut was made by
  an LLM; there was no second reader. Citations are byte ranges so a human can
  audit each in minutes; a human review of `decisions.json` is recommended before
  the test split is unsealed. ACS-no labels that rest on a confirmed alternative
  diagnosis without an explicit ACS exclusion (about 26 of 71 ACS-no cases, grep `acs_basis`) are weaker than those with explicit exclusion.
* Inclusion order was PMCID order. In the widening pass about 200 screen-passers
  were read at case level and 379 were bulk-excluded by a logged rule (off-scope
  title, no chest-pain term in the opening case sentences, or title plus opening
  sentences read). Bulk exclusions carry `triage_class` in `decisions.json` and
  are the first place to look for missed cases. One fetch-list entry
  (PMC13857352) could not be retrieved (`unadjudicated.json`).
* A reviewer should note one possible circularity: the ADJ48 vignette format and
  rulebook vocabulary were read before curation; presentations were cut by clinical
  timing, not by what the rulebook can parse.

## Syntax rewrite, 2026-12-25

The frozen pre-test rulebook was rewritten by the ADJ trust codemod (`trust X` to
`@trust(X)`; its seven multi-society `consensus` clauses to `@multi_society`) and
re-pinned:

* `adj48/rulebook.adj`: `d5fa760fccef9aef12cf7a1fc8469da43821328054b513e32fe02fc531af97c6`
  to `bfcff5fd8576a671b56a11dd4246c18db63dc4ff0f2da84d55d355f950a89154`.
* `MANIFEST.json` (only its rulebook digest changed):
  `b758d1e90e7254d91880b35245784284acf04fe0764080956b9e5df3d30152bd`
  to `c33089736937525aa36081a6d313b187bde606d7f556999bd01877f07af7aae7`.

The training dataset under `training/` was built from the old bytes and still
records them. Meaning is unchanged: see [ADJ-ANNOTATIONS](../../ADJ-ANNOTATIONS.md) section 13.
