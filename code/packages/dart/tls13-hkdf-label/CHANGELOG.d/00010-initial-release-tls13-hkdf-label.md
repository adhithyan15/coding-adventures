## 0.1.0

- Initial Dart lane of the tls13-hkdf-label identity:
  RFC 8446 `HkdfLabel` framing with fixed-memory
  `HKDF-Expand-Label` and `Derive-Secret` composition.
- Tests mirror the reference suite (16 unit tests plus the
  6+5-case JSON corpus replay), add 11 edge tests, 4 seeded
  property tests over the in-lane `pbt` package, and a
  2,000-iteration campaign over the in-lane `fuzz` package;
  100% line coverage with all branches hit.
