## [0.1.0] - 2026-12-26

### Added

- `sat` module: encodes one run of a workflow as CNF (pure, DIMACS output)
  and proves I1, I4, I5 and I7 over every combination of step failures and
  cancellations, through an injected `Solver`. Counterexamples are replayed in
  the simulator; exhaustive enumeration cross-checks the solver on small
  graphs.
