## [Unreleased] - gate formula sources are exposed

- `LoweredProgram::gate_formula_sources` keeps the full provenance of formulas
  applied on a predicate gate's right-hand side, so `adj-verify` can audit it.

