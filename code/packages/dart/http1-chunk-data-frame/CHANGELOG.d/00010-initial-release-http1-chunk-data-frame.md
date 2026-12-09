## 0.1.0

- Initial Dart lane of the http1-chunk-data-frame identity:
  borrowed frame decoding with exact-CRLF validation, the
  caller-owned limit, redacted rendering, and the
  seven-variant error type.
- Tests mirror the reference suite (8 tests), add 13 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
