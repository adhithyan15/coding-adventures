## 0.1.0

- Initial Dart lane of the tls13-alert-message identity:
  exact two-octet decoding with fail-closed dispositions,
  standard-only fatal-aware encoding, and the redacted error
  type.
- Tests mirror the reference suite (10 tests), add 6 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
