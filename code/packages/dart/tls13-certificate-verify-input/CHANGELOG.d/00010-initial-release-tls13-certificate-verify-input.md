## 0.1.0

- Initial Dart lane of the tls13-certificate-verify-input
  identity: exact RFC 8446 section 4.4.3 signed-input
  framing into caller-owned memory (zero dependencies).
- Tests mirror the reference suite (7 unit tests plus the
  crate doctest), add 5 edge tests, 1 seeded property test
  over the in-lane `pbt` package, and a 2,000-iteration
  campaign over the in-lane `fuzz` package; 100% line
  coverage with all branches hit.
