## 0.1.0

- Initial Dart lane of the rsa-pss-encoded-message-layout
  identity: exact outer-shape validation with borrowed
  field views, the validated policy type, and the redacted
  error types.
- Tests mirror the reference suite (10 tests), add 6 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
