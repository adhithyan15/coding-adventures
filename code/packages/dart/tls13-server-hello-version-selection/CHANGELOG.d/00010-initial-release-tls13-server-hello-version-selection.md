## 0.1.0

- Initial Dart lane of the
  tls13-server-hello-version-selection identity:
  attach extension-context and `supported_versions`
  evidence to a prior cipher-suite selection (promote
  after `dart-tls13-extension-block` +
  `dart-tls13-extension-context-policy` +
  `dart-tls13-server-hello-message` +
  `dart-tls13-server-hello-selection` +
  `dart-tls13-supported-versions`).
- Tests mirror the reference suite (8 tests), add 8 edge
  tests, 2 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
