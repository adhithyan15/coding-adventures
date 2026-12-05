## 0.1.0

- Initial Dart lane of the cdcl-sat identity: the CDCL search
  (`Solver`, `solve`/`solveWithAssumptions`, models, failed cores,
  conflict/work budgets, DRAT proof logging), the strict DIMACS
  reader/writer (`Cnf`, `parseDimacs`, `writeDimacs`), and the
  `Var`/`Lit`/`LBool`, Luby, proof-step, and VSIDS-heap units with
  verbatim error texts.
- Tests mirror the reference suite (41 unit tests plus 3 doc
  examples, 41 integration tests incl. kernel-certified proofs and
  the exact search-statistics fingerprint), add 15 edge tests, 5
  seeded property tests over the in-lane `pbt` package, and a
  2,000-iteration campaign over the in-lane `fuzz` package; 100%
  line coverage and all callable functions (the lone misses are the
  synthetic `LBool`/`SolveResult` enum constructors).
