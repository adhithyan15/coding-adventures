- **`decompression_bounds` no longer skips thin evidence** (finding 2, low).  Every
  `output-bound` suite must have run at least one case (`cases + iterations >= 1`) and every
  `output-bound` entry must carry both `max_observed_heap` and `bound_at_max`; a missing
  field is refused by name instead of the entry being skipped.  Checking that the document's
  `output` magnitude matches the cited bound needs the manifest to record the evaluated
  `output` bound, so it is backlog row LP-010a.  Tests: `tests/test_lzw_report.rs`.
