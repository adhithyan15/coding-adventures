# ADJ106 phase 0b: post-cutoff Naranjo-scored pharmacovigilance case benchmark

A frozen, leakage-audited benchmark for the task "given a case narrative, assess
whether the suspected drug caused the adverse event". Design copied (and credited)
from the ADJ105 chest-pain benchmark: same cutoff, canonical-text-plus-byte-range
citations, hash split, licence handling, leakage audit and `verify` command.

Ground truth is the case authors' own published **Naranjo** total and/or category
(definite >= 9, probable 5-8, possible 1-4, doubtful <= 0), with a byte-range citation
into the canonical text. Per-item answers (4 cases) and a stated WHO-UMC category
(15 cases) are recorded where the authors state them.

## Result in one table

| Item | Value |
|---|---|
| Included cases | **165** (target was >= 150) |
| Split rule | `int(sha256(PMCID)[:8],16) % 100 < 30` -> dev, else test |
| dev / test | 52 / 113 |
| Cutoff | Europe PMC FIRST_PDATE >= 2026-07-01 (window to 2026-12-31) |
| Category (dev) | probable 38, possible 9, definite 5, doubtful 0 |
| Category (test) | probable 85, possible 27, definite 1, doubtful 0 |
| Naranjo total stated / category only | 145 / 20 |
| Category stated / derived from stated total | 155 / 10 |
| Licences | cc by 123, cc by-nc-nd 30, cc by-nc 9, cc by-nc-sa 3 |
| Texts redistributed in `cases_open/` | 135 (cc by, cc by-nc, cc by-nc-sa); the 30 cc by-nc-nd cases are IDs, hashes and ranges only |

Funnel numbers (with the query strings) are in `STAGE_COUNTS.json`; per-case
include/exclude and reasons are in `decisions.json`; exclusions are listed in
`exclusions.json`.

## Files

| File | Purpose |
|---|---|
| `MANIFEST.json` | the frozen benchmark: hashes, split, ground truth, citations, presentation ranges |
| `cases_open/<PMCID>.json` | canonical text and presentation for redistributable licences |
| `decisions.json` | LLM curator decisions (include/exclude, reason, sentence spans, cuts, truncations) |
| `exclusions.json` | excluded screen-passers with reasons |
| `STAGE_COUNTS.json` | counts at every stage plus the exact Europe PMC queries |
| `europepmc_counts.json`, `candidates.json`, `xml_hashes.json`, `screen_all.json`, `screen_stages.json` | stage inputs (candidate abstracts stripped from `candidates.json`) |
| `audit_report.json`, `audit_resolutions.json` | leakage audit output and the logged cut/waive resolution of every flag |
| `canon.py` | JATS to canonical text (adapted from ADJ105, adds `<!ENTITY` rejection) |
| `fetch_cases.py` | `counts`, `search`, `fetch`, `verify` (PMCID validation, response cap, < 2 req/s) |
| `curate.py` | `screen`, `view`, `brief`, `build` |
| `leakage_audit.py` | independent audit of presentation and ground-truth citations |
| `stage_counts.py` | recomputes `STAGE_COUNTS.json` |
| `negative_controls.py` | feeds `verify` and the audit corrupted manifests and hostile XML; every one must be rejected cleanly |

## Pipeline

1. **Search** Europe PMC (`OPEN_ACCESS:y`, FIRST_PDATE window) for "Naranjo" and for
   "WHO-UMC" / "Uppsala Monitoring Centre" in full text. Union: 720 candidates
   (317 carry a case-report flag). Hit counts for every query variant, including
   non-OA, are in `STAGE_COUNTS.json`.
2. **Fetch** full-text XML (556 of 720 retrieved; see limitations), hash each file.
3. **Deterministic screen**: the body (outside title/abstract) must mention Naranjo,
   and a result (number or category) must appear in the same sentence or paragraph.
   WHO-UMC-only papers are excluded by the Naranjo criterion.
4. **Case-level reading by an LLM curator** (see limitations): include only if one
   suspected drug-event pair (or a clear primary pair), the authors state a Naranjo
   total or category explicitly, and a usable narrative precedes the assessment.
5. **Presentation** = body narrative from the first case sentence to the first
   discussion-type heading, minus (a) every sentence stating the score, category or
   item answers (these are the ground-truth citations and never overlap the
   presentation), (b) sentences matching conclusion wording, (c) interpretive
   subsections. Narrated dechallenge/rechallenge, timeline, labs and alternative
   causes are kept. Title and abstract are never part of the presentation.
6. **Leakage audit** (independent regexes: tool names, causality words, conclusion
   wording such as "induced", "likely", "secondary to", labels such as
   "anaphylaxis", challenge words, shared abstract shingles, the authors' own score
   number). Tool-name and causality flags can only be cut. 95 flags remain on the
   frozen presentations, every one resolved by a logged waiver with a reason; 20 flags
   found earlier were resolved by cuts or truncations (examples below). The audit
   exits non-zero while any flag is unresolved.

Examples of cuts: PMC13571332 sentence "...supports drug toxicity as the underlying
etiology" removed; PMC13736744 clause ", consistent with new-onset hyperglycaemia secondary
to teprotumumab exposure" truncated; PMC13593776 "esomeprazole had already triggered
severe anaphylactic shock" removed; PMC13676023 "Given clinical suspicion of N2O toxicity,"
truncated; PMC13539822 "raised suspicion that the symptoms might be related to the
medication" removed.

## Verification

- `python3 fetch_cases.py verify` re-downloads each case and re-checks XML hash,
  canonical hash, presentation and citation hashes and byte ranges. Use
  `--only <PMCIDs>` for the ND cases and `--xml-dir <cache>` for an offline check.
- Offline check against the cached XML: 165/165 passed. Online check of the 30 ND cases
  is reported in the commit hand-off.

## Limitations (read these)

- **Curation was done by an LLM** (Claude): include/exclude, which sentences carry the
  conclusion, which drug-event pair is primary. Decisions and reasons are logged but not
  human-reviewed. A human should audit `decisions.json` and the waived flags.
- **Ground truth is author-assigned and subjective.** Naranjo scoring is itself
  inconsistent between assessors; some authors' item points are not valid Naranjo
  values. We record what they state, not what a re-scoring would give.
- **Category imbalance**: probable dominates (123 of 165); no doubtful cases (authors
  rarely publish a score <= 0 for their own suspect); definite only 6. Test has a single
  definite case. Report per-category metrics, not just accuracy.
- **Incomplete candidate pool**: 164 of 720 candidates (none case-report flagged, mostly
  studies and reviews) could not be fetched before the Europe PMC server became too slow.
  Case-report-flagged candidates were fetched first, so the loss is expected to be small
  but is not zero. The screen is regex based and can miss unusual wording.
- Self-selected population: papers that choose to report a Naranjo score.
- Presentations are joined from sentence spans; truncations can leave small punctuation
  gaps. Per-item answers exist only where given in prose (tables are not in canonical text).
- Vaccine and supplement cases are included when the authors scored one agent.
- Combined therapy cases are included only when the authors assess a clear primary pair.
- The curator's "multi-drug" hint used candidate abstracts; abstracts are stripped from
  the committed `candidates.json`, so `curate.py screen` reproduces the pass/fail stages
  but not that hint exactly.
- Residual leakage is possible: regexes cannot see paraphrase, and waived flags are
  judgments. Models may also know these papers if trained after the cutoff.

## Licence table

Texts are redistributed only for licences that permit it (cc by, cc by-nc, cc by-nc-sa;
attribution is carried in each `cases_open` record via PMCID/DOI). cc by-nc-nd cases
carry no text; reconstruct with `fetch_cases.py verify`. Counts above.
