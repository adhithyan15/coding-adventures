## 0.1.0

- Initial Dart lane of the x509-subject-alt-name identity:
  bounded RFC 5280 values with DNS/IP retention, opaque
  counting, and nine redacted error kinds.
- Tests mirror the reference suite (14 tests), add 8 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
