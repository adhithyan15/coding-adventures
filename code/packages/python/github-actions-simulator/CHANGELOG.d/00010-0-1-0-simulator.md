## [0.1.0] - 2026-12-26

### Added

- A deterministic fake GitHub Actions runner (spec CI-S18): strict workflow
  loader, bounded `if:` parser, discrete-event engine covering needs, status
  functions, continue-on-error, timeouts, permissions, concurrency groups,
  artifacts and re-runs.
- Fakes for the step executor, clock, artifact store, gh-pages remote and
  concurrency controller, a CWE-labelled fault catalogue and checks for
  invariants I1-I9.
- Unit, property, fuzz and fault tests with negative controls.
