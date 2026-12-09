## 0.1.0

- Initial Dart lane of the x509-subject-key-identifier
  identity: 2.5.29.14 identifier validation, exact-OCTET-STRING
  payload decoding under a caller-owned ceiling, and the
  five-variant redacted error type plus the validated policy
  type.
- Tests mirror the reference suite (6 tests), add 7 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
