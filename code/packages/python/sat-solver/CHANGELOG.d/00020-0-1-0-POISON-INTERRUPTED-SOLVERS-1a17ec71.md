### 0.1.0 (poison interrupted solvers)

- A solver that an exception other than `SatError` has escaped now refuses every
  later call with `SolverPoisoned`; reused, it could answer `Unsat` wrongly.
- `parse_dimacs` reads a line one word at a time, so `max_literals` bites before
  a long line is split.
- README: "Using Unsat as a proof".
