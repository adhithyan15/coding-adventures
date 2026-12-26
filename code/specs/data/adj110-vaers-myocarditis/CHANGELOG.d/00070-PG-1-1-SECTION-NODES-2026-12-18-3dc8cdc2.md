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

