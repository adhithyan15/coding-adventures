## 0.1.0

- Initial Dart lane of the rsa-pss-data-block identity:
  exact `PS || 0x01 || salt` validation with borrowed salt
  views, the validated policy type, and the redacted error
  types.
- Tests mirror the reference suite (10 tests), add 4 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
