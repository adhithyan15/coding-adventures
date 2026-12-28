## Unreleased

### Fixed
- Load clauses with set-backed duplicate/tautology detection (linear) instead
  of a nested scan (quadratic on hostile long clauses, outside budget cover).
- Preserve pending trail work when a propagation step budget is exhausted, and
  retain permanent root conflicts discovered through public propagation.
- Clear stale failed-assumption cores after known-root contradictions and reject
  malformed DIMACS headers with prefixes or extra fields.
- Document failed cores as sound, duplicate-free subsets without minimality or
  ordering guarantees.
- Add 64 seeded stateful differential traces and a bounded 2,500-iteration
  mutation campaign with independent signed-CNF model and core checks.

