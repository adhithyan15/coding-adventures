## 0.1.0

- Initial Dart lane of the lang-refinement-checker identity:
  the per-binding Checker with concrete fast path and solver
  fallback, the function-scope CFG walker with substitution,
  the module-scope call-site checker with opt-out registry,
  and the solver-free program annotation auditor, with
  verbatim messages and outcome texts.
- Tests mirror the full reference suite (90 tests), add 27 edge
  tests, 5 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line, branch, and function coverage.
