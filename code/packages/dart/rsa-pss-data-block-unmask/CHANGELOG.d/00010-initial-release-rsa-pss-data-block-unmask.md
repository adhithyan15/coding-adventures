## 0.1.0

- Initial Dart lane of the rsa-pss-data-block-unmask identity:
  validated-ceiling XOR unmasking with the high-bit clear,
  borrowed evidence, and the two redacted error types.
- Tests mirror the reference suite (9 tests), add 12 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
