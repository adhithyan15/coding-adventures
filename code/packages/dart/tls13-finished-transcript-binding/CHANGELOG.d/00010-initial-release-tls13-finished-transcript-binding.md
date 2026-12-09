## 0.1.0

- Initial Dart lane of the tls13-finished-transcript-binding
  identity: snapshot one selected transcript and pass only
  that snapshot to one derived Finished key (promote after
  `dart-tls13-finished` + `dart-tls13-transcript`).
- Tests mirror the reference suite (7 unit tests), add 4
  edge tests, 1 seeded property test over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
