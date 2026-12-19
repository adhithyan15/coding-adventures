---
category: Testing & coverage
---

# Adding a lang_matrix PROGRAMS row means updating three pinned counts: the feature-coverage tuple, the per-language BEAM corpus count and LANG-VM-FEATURE-COVERAGE.md

The #21477 shift fix added seven Nib rows to `lang-aot/tests/lang_matrix.rs`
`PROGRAMS`. Each new row passed on all eight columns, but two tests on the
`feature_cover` BUILD line failed, and only on a full local run (about 26 minutes):

- `feature_coverage_doc_counts_match_programs_source` pins `(Language::Nib, rows, cells)`;
- `portable_text_stdout_nib_beam_corpus` pins how many Nib rows it executes on BEAM.

`code/specs/LANG-VM-FEATURE-COVERAGE.md` declares the same row and cell numbers.

The fix: recompute the counts from source. Rows are the number of
`Prog { lang: Language::X, .. }` entries, and cells are the sum of
`backends.len()`, Beam included. Then update all three places together.

To do differently: when a change adds or removes `PROGRAMS` rows, grep the
file for the old row count (for example `assert_eq!(executed, N)` and the
`(Language::X, N, M)` tuple) and update the doc in the same commit. Then run
those two tests by name before the long matrix line.
