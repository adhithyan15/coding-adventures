### Fixed

- A `SatError` from the solver, including `SolverPoisoned`, is reported as
  `Unknown` and so never counts as a proof.
