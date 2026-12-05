## 0.1.0

- Initial Dart lane of the gfm-parser identity: two-phase block/inline
  parsing into `document-ast` with the TE04 extensions, Unicode tables
  (punctuation, lowercase, alnum) extracted from the reference data.
- Tests mirror the reference suite (all 33 tests) and add the TE04
  oracle, a Rust-vs-Dart differential over the CommonMark 0.31.2
  corpus, seeded property tests, and a hostile fuzz campaign; 100%
  line, branch, and function coverage.
