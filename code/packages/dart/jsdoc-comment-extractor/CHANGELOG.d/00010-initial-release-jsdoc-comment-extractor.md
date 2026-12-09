## 0.1.0

- Initial Dart lane of the jsdoc-comment-extractor identity:
  raw-source JSDoc scanning with marker stripping,
  continuation-prefix removal, byte spans, and the explicit
  Rust whitespace table.
- Tests mirror the reference suite (14 tests), add 13 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
