# Changelog -- ADJ110 myocarditis and pericarditis from VAERS: provenance graphs, CPU reasoning

## PG-1.1: Section nodes (2026-12-18)

The format change of README 5.3 and ADJ-PROVENANCE-GRAPH PG-1.1, in the Rust crate and
this Python reference together (spec 10.2 lists the decisions).

* `pg.KINDS` gains `Section`. A Section is structural, like a Sentence: its span is the
  field's bytes (never the header line), it is not a mention (V2 skips it, V9 does not
  count it as covering bytes, so headers stay in the measure), and it lowers as a
  `node/6` fact with its type, its `Contains` edges as `edge/6`.
* V4 (`verify.py`): the containment table `CONTAINS` (Document -> Section, Sentence,
  Entity, Discarded; Section -> Sentence; Sentence -> mentions); in a graph with any
  Section, a Sentence directly under the Document fails; Section spans may not overlap
  another Section's (`overlapping_sections`, one sort and sweep). All are V4.
* `rulebook/schema.py`: the ADJ110 schema gains the Section types `symptom_text`,
  `lab_data`, `history` and `cur_ill`, and `schemas/adj110.json` is regenerated (62 type
  words). ADJ109's schema is unchanged, so its graphs verify exactly as before.
* `pgraph/pg3_crosscheck.py`: half the ADJ110 documents are sectioned, in the 5.3 header
  layout, and seven mutation classes break Sections (`section_outside_document`,
  `section_past_end` (V1), `sentence_across_sections`, `mixed_sections`,
  `overlapping_sections`, `section_under_section`, `section_type` (V5)). Every class
  fires its aimed-at check on every case.
* `results/pg3_crosscheck.json` rerun (default corpus): 24,012 graphs, 105 classes (was
  98); Rust agrees on all 24,012, including 697,105 lowered lines (was 496,987) and 4,696
  `cmp` lines (was 2,806); the control disagrees on 1,242 (was 1,246).
* Tests: `test_pgraph.py` 190 (+18: the sectioned fixture and a negative control per
  Section rule, the sweep, 20,000 overlapping Sections), `test_pg3.py` 227 (+16: the new
  classes on both schemas, the sectioned corpus), `rulebook/test_rulebook.py` 27 (+1: a
  sectioned graph grades exactly as its flat graph). `test_pg2.py` passes unchanged; the
  PG-2 rerun on the private dev graphs is the owner's.

## PG-3: the Rust implementation becomes the primary one (2026-12-18)

* New crate `code/packages/rust/adj-provenance-graph` (library `adj_provenance_graph`,
  executable `pgraph`). It ports `pg.py`, `values.py`, `verify.py`, `lower.py` and
  `rulebook/compare.py` module by module. See its README and CHANGELOG.
* Schema files: `Schema.to_json` and a strict `Schema.from_json`. New `gen_schemas.py`
  writes `schemas/adj109.json` and `schemas/adj110.json`, which both implementations read.
  A test checks each file against its Python definition both ways.
* Rules pinned down in the reference while porting. Each is now the same in both
  implementations:
  * an integer outside the signed 64-bit range is V8, not an unbounded Python int;
  * a string with a lone surrogate (`\ud800`) is V8. A surrogate pair is fine;
  * ids are ordered by their ASCII digits only (`id_number`). Before, `int()` also
    accepted signs, spaces, underscores and non-ASCII digits. An id with no number has
    no canonical form, which is V10.
* Bug fixed in both: `compare.lower_cmp` did not check the document atom, so an atom
  such as `c0), evil(x` was spliced into the Adj-Lang program. It is now refused, as
  `lower` already refused it.
* New `pgraph/pg3_crosscheck.py` and `results/pg3_crosscheck.json` (counts only):
  * the corpus is seeded and synthetic: 24,012 graphs over both schemas, 12,000 valid
    and 12,012 with one mutation each;
  * the 98 mutation classes cover V0 to V10, every value shape and both schemas;
  * Rust agrees with Python on all 24,012: failure codes, V9 measure, canonical
    rewrite, canonical bytes, digest, 496,987 lowered lines and 2,806 `cmp` lines;
  * the negative control (`--features control-skip-v5`) disagrees on 1,246;
  * every aimed-at check fired on every case meant to trigger it;
  * one core: Python 761 graphs/s, Rust 4,836 graphs/s (printed, not written).
* `pgraph/test_pg3.py`: 210 tests (one needs the two Rust builds). `test_pgraph.py`
  gained 42 tests for the pinned rules and the schema files. `rulebook/test_rulebook.py`
  gained the atom check.
* Speed and agreement on the private ADJ109 dev graphs (spec 10.1 "Speed"; timings only):
  * Rust agrees with Python on all 5,209 graphs;
  * on one core, Python does 7,172 graphs/s and Rust (`pgraph batch`) 36,576.
* PG-2 reruns byte-identical after the tightened reference rules (5,209/5,209).
* Security review fixes, made in both implementations (spec 10.1 "As built"):
  * `lower.py` and `compare.lower_cmp` check every token they write against its slot's
    whitelist, so they no longer rely on V5;
  * `Schema` refuses empty, repeated and overlapping functional groups, and caps type
    words at 4,096, relations at 1,024, pairs at 65,536 and groups at 64. V5 counts
    single-valued edges in one walk over the edges;
  * `check_graph` keeps 64 messages per check, plus a summary.

  The tests are new in `test_pgraph.py` (23) and `rulebook/test_rulebook.py` (3).
  The cross-check still agrees on 24,012 of 24,012. The control now disagrees on
  `lowered` for 524 graphs, not 806, and its total stays at 1,246.

## phase 1b, part 2: the rulebook in two implementations (2026-12-18)

* Spec first (README 6.4a, committed before the code). One addition with the code: the
  exact condition for `upgrade_blocked(troponin_limit_unknown)`.
* New `rulebook/schema.py`: the ADJ110 graph schema (README 5), checked by the PG-1
  verifier.
* New `rulebook/compare.py`: the comparison stage.
  * It turns each `limit_of` edge between quantities in the same unit into a
    `cmp(Doc, Value, Limit, gt|eq|lt)` fact.
  * The comparison is exact, in `Decimal`, and accepts only a `Verified` graph.
  * Adj-Lang rule bodies cannot compare yet (issue #21937).
* New `rulebook/myocarditis.py` (the Python reference) and `rulebook/myocarditis.adj`
  (the Adj-Lang rulebook). They give the same outputs and the same support sets for:
  * myocarditis: 9 ordered rows, with typed abstention only where the missing piece
    could change case / not a case;
  * pericarditis: two or more distinct criteria;
  * myopericarditis;
  * `upgrade_blocked`.
* New `rulebook/equivalence.py`, with three suites:
  * singles: every mention type × polarity × modality × subject × age band;
  * every troponin structure;
  * seeded random combinations.
  The negative control removes `pleuritic_pain` from the pericarditis chest criterion.
* `rulebook/test_rulebook.py`: 19 tests on hand-built cases, the comparison stage,
  answer parsing and the suites. 93% line coverage; the uncovered lines are the CLI
  driver, which the full run exercises.
* `results/rulebook_equivalence.json`: 23,006 of 23,006 cases agree (singles 2,646, troponin 360,
  random 20,000), on outputs and support sets. Every one of the 9 myocarditis outputs
  occurs. The negative control gives 604 mismatches. `lower_cmp` now checks its
  document atom, after the security review.

## phase 1b, part 1: the 2021 build (2026-12-18)

* Spec first (README 4.1, 4.1a, 4.2):
  * the seed screen v1 is fixed;
  * `LAB_DATA`, `HISTORY` and `CUR_ILL` are kept locally (not MedDRA);
  * near-duplicate grouping with ADJ107's MinHash runs before splitting. This replaces
    the phase-0 line saying a VAERS id series links siblings: no such field exists.
* New `builder/screen.py` (the seed screen) and `builder/build.py`:
  * the zip is checked against its pinned digest and member sizes, read through one file
    descriptor;
  * `__MACOSX/` metadata is ignored and any other unexpected member fails the build;
  * the data CSV is streamed;
  * per-report output goes through `open_private`.
* `builder/test_builder.py`: 30 tests on an in-memory zip.
* `results/build_2021.json` (counts only; README 4.3):
  * 7,064 screened reports, equal to the feasibility count;
  * 6,401 groups; train/dev/test 4,881 / 1,040 / 1,143;
  * 793 reports have their troponin only in `LAB_DATA`.

## PG-2: ADJ109's decisions through the graph path (2026-12-18)

* New `pgraph/pg2_equivalence.py`. Every ADJ109 dev report goes:
  1. from flat facts to a graph (`from_flat`, with ADJ109's sentence segmenter);
  2. to PG-JSON;
  3. through verify, V0 to V10;
  4. then through both the Python view and `decide()`, and the Adj-Lang path (lowering,
     plus the view rules, plus the unchanged `seriousness.adj` in the real `adjrun`).
  All three decisions are compared: output, criteria met, and rejection reasons.
* Results (`results/pg2_equivalence.json`, counts and digests only):
  * 5,209 of 5,209 graphs verified, covering 1,307 facts;
  * both paths agree with the flat path on 5,209 of 5,209 reports;
  * negative controls (a view that reads `Denied` as affirmed, in Python and in
    Adj-Lang) found 38 mismatches each;
  * 5,169 graphs are flat trees, and 40 carry attribute edges: 88 `Before`, 16
    `about_subject`, 2 `in_setting`;
  * every attribute cue was located in its sentence, so all 106 attribute edges are
    `extracted`;
  * a rerun on the committed code gave byte-identical results, including the combined
    graph digest.
* `pgraph/test_pg2.py`: 11 tests for offsets, cue location and the per-report graph,
  plus a fixture run through `adjrun` when `ADJRUN` is set.

## PG-1: the provenance-graph reference (2026-12-18)

* New `pgraph/`, the Python reference for ADJ-PROVENANCE-GRAPH:
  * `pg.py`: the canonical PG-JSON writer, plus a reader that treats its input as
    untrusted. Size and nesting depth are checked before parsing. Duplicate keys,
    floats, NaN and unknown fields are refused.
  * `values.py`: the deterministic quantity, date and duration reader.
  * `verify.py`: verifier checks V0 to V10. It is fail-closed and reports every failure.
  * `lower.py`: lowers a graph to Adj-Lang `node/6`, `value/3` and `edge/6`. It accepts
    only a verified graph.
  * `adj109_view.py` and `.adj`: ADJ109's `fact/7` as a view over the graph, in Python
    and in Adj-Lang.
* 102 tests, 99% line coverage, with a negative control for every check. All 729 ADJ109
  facts round-trip through flat -> graph -> verify -> view. The Adj-Lang view runs
  through the real engine on a fixture, and the rulebook's decision there matches
  Python's.
* Spec sync (ADJ-PROVENANCE-GRAPH): changes to the spec made during implementation:
  * ids are `n<k>` and `e<k>`, ordered by number, with span-less nodes first;
  * a score has one spelling, with no trailing zeros;
  * V4 now lists the containment kinds and says that `Contains` is structural;
  * V5 gains single-valued relation groups;
  * V10 requires the verifier's input to already be canonical;
  * the value JSON shapes;
  * 6.3 gains the setting edge and the default-means-no-edge table. The first draft
    named only the subject and timing edges.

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
