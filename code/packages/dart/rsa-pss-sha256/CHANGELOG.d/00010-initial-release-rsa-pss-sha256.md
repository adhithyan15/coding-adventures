## 0.1.0

- Initial Dart lane of the rsa-pss-sha256 identity:
  exact RFC 8017 EMSA-PSS SHA-256 encoded-message validation
  for the fixed 32-byte-salt / 0xbc profile, with the two
  redacted error types.
- Tests mirror the reference suite (4 tests), add 13 edge
  tests, 5 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
