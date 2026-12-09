## 0.1.0

- Initial Dart lane of the tls13-key-share-entry identity:
  exact group/payload validation, entry-prefix decoding with
  remainders, caller-storage encoding, and the six-variant
  redacted error type.
- Tests mirror the reference suite (7 tests), add 6 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
