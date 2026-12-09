## 0.1.0

- Initial Dart lane of the
  tls13-encrypted-extensions-message identity: exact
  `EncryptedExtensions` bodies bound to the structural
  extension decoder (promote after
  `dart-tls13-extension-block`).
- Tests mirror the reference suite (4 tests), add 5 edge
  tests, 2 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
