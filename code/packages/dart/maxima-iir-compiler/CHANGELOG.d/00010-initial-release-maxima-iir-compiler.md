## 0.1.0

- Initial Dart lane of the maxima-iir-compiler identity: a
  direct re-export of the macsyma lane's `compile`,
  `compileSource`, and `MacsymaIirError` with no shim.
- Tests mirror the reference suite (5 tests), add 6 edge
  tests, 1 seeded property test over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; coverage is vacuous (zero-line re-export,
  no gate by design).
