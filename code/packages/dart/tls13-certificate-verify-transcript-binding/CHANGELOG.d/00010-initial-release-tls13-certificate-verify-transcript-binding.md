## 0.1.0

- Initial Dart lane of the
  tls13-certificate-verify-transcript-binding identity:
  snapshot one selected transcript, frame/hash/verify its
  exact CertificateVerify input, advance an owned
  transcript with the authenticated encoding, and continue
  to Finished (promote after `dart-tls13-transcript` +
  `dart-tls13-rsa-pss-certificate-verify` +
  `dart-tls13-finished-transcript-binding`).
- Tests mirror the reference suite (16 tests), add 4 edge
  tests, 1 seeded property test over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
