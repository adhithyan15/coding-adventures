## [Unreleased] - every stdlib worked query example is run and its answers pinned

- New `tests/stdlib_query_examples_e2e.rs` runs every `*.query.adj` under `adj-facts-stdlib` and
  `adj-formula-stdlib` through the CLI and compares each answer with the `query-expectations.tsv`
  in that tree. It fails on a missing, orphaned or changed expectation, on a CLI error, and on a
  question with no result.
- The pinned answers include the source changes and deletions of #22607 and #22611. No CLI code
  changed.
