## Unreleased: build leaves a release library

### Changed

- The BUILD rebuilds without the `panic-probe` feature after the tests, and
  checks that the library it leaves has no panic probe.
