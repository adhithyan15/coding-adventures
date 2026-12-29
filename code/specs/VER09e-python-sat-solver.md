# VER09e: Python CDCL SAT Solver and Tseitin Gates

**Status:** Implemented in `coding-adventures-sat-solver` at
`code/packages/python/sat-solver`.
**Builds on:** [VER09](VER09-cdcl-sat.md), [VER09a](VER09a-typescript-sat-solver.md),
[VER09b](VER09b-go-sat-solver.md).

## 1. Purpose

A dependency-free Python port of the dedicated TypeScript and Go `sat-solver`
packages, for callers that use UNSAT as evidence that an invariant holds (first
consumer: a CI deploy-workflow simulator). Correctness matters more than speed.

## 2. Contract

* Literals are packed as `2*var + sign` (sign 1 is negated), as in the other ports.
* `Solver.new_var`, `add_clause`, `solve(assumptions, *, max_conflicts,
  max_decisions, max_steps)`, `propagate`, `reset`.
* `solve` returns `Sat(model)`, `Unsat(core)` or `Unknown(reason)`. An exhausted
  bound is always `Unknown`, never a guess. The core is a duplicate-free,
  sufficient (not necessarily minimal) subset of the assumptions; it is empty
  when the formula is contradictory without assumptions.
* Two-watched literals, first-UIP learning, non-chronological backjumping, VSIDS
  with phase saving, Luby restarts, learnt-clause reduction.
* State ceilings (variables, clauses, input literals, stored literals) may be
  lowered, never raised.
* If anything other than a `SatError` escapes a solver method, the solver is
  poisoned: every later call raises `SolverPoisoned`. A half updated solver can
  answer `Unsat` wrongly. There is no wall clock, randomness or I/O.
* `CnfBuilder` offers Tseitin `and`, `or`, `not`, `implies`, `equiv`, `ite`.
  Operands must already be allocated. Gates are failure-atomic.
* `parse_dimacs` / `write_dimacs` take and return strings. Parsing is strict and
  bounds input size, variables, clauses and literals; errors are typed.

## 3. Differences from the other ports

* Added: a per-call decision budget (`max_decisions`). Assumption levels do not
  count as decisions.
* Not ported: XOR, adders and bit-vector helpers.
* `solve` always returns the solver to decision level 0; the model is carried by
  the `Sat` result and is not read back from the solver.
* Gate operands naming unallocated variables are refused. (Allocating the gate
  output first could otherwise reuse the operand's variable index.)
* Learnt-clause reduction triggers on the count of live learnt clauses.

## 4. Evidence

The package consumes the shared stateful corpus
`fixtures/sat-cnf-v1/cases.json` (digest and case IDs pinned), compares against a
brute-force oracle with property and fuzz tests, and requires more than 95% line
and branch coverage. No proof of the solver itself and no UNSAT certificate
(DRAT) is produced: an UNSAT answer is as trustworthy as this implementation and
its tests.
