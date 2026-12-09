## 0.1.0

- Initial Dart lane of the basic-semantic-tokens identity: the
  nine-kind classifier with line labels and both function
  families, position/width triples, and both entry points
  over the BASIC lexer.
- Tests mirror the reference suite (9 tests), add 14 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
