## 0.1.0

- Initial Dart lane of the tls13-key-update-message identity:
  exact RFC 8446 section 4.6.3 framing with the two-value
  request enum, both directions of the codec, and three
  payload-free errors.
- Tests mirror the reference suite (7 tests), add 7 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
