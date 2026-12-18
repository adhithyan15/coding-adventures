# Changelog -- ADJ110 myocarditis and pericarditis from VAERS: provenance graphs, CPU reasoning

## phase 0: spec (2026-12-18)

* README: the experiment.
  * Myocarditis and pericarditis after mRNA vaccination in VAERS, graded with the CDC
    case definitions by a small CPU extractor that emits provenance graphs, plus an
    Adj-Lang rulebook with constraint solving.
  * The screen, splits, task graph vocabulary and schema, the working transcription, and
    the clinician-policy points with their defaults and typed abstentions.
  * Labels under the owner's terms rules, arms (G0, G, F, L-direct, L-graph, Oracle),
    metrics, the clinician collaboration, the correction-loop study, phases and
    expectations.
* Feasibility on 2019, counts only: 22 of 50,742 narratives mention myocarditis and 29
  mention pericarditis, so 2021 data is needed.
* New general spec `code/specs/ADJ-PROVENANCE-GRAPH.md`:
  * the byte-provenance graph format a small extractor emits, built on
    `adjudication-ir`;
  * a flat fact is the one-node case;
  * verifier invariants V0-V10, the PG-JSON serialization, and lowering to adj-lang;
  * staging PG-1 to PG-4.
* The transcription was checked against MMWR Table 1, supplied by the owner and pinned by
  digest, not committed. Seven divergences from the phase-0 paraphrase were corrected
  (README 6.5):
  * the child-symptom alternative (under 12 years, at least 2 symptoms);
  * pericarditis counts any acute chest pain;
  * the subclinical category and the autopsy route;
  * the three named ECG groups;
  * Lake Louise original or revised;
  * the full "no other cause" wording.

  The node vocabulary and outputs were updated to match, and an MRI policy point was
  added.
* 2021 feasibility, counts only: 660,536 mRNA-vaccine reports, 4,317 of which mention
  myocarditis or pericarditis and 7,064 of which pass the screen. 2022 is not needed.
* `data/MANIFEST.json` pins the owner's 2021 zip and the MMWR PDF by sha256.
