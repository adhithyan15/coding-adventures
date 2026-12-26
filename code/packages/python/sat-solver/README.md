# coding-adventures-sat-solver

A small, bounded CDCL SAT solver in pure Python, with Tseitin gates and DIMACS
read/write. Spec: [VER09e](../../../specs/VER09e-python-sat-solver.md). It is a
port of the TypeScript and Go `sat-solver` packages, built for proving
invariants: ask for a counterexample, and `Unsat` means there is none.

## Where it fits

It depends on nothing and declares no host capabilities: no files, network,
clock, randomness, environment or processes. DIMACS goes in and out as strings.

## Literals

`literal = 2 * variable + sign` (sign 1 is negated). `make_lit(var, negated)`,
`negate`, `lit_from_dimacs(-3)`, `lit_to_dimacs`.

## Solving

```python
from coding_adventures_sat_solver import Sat, Solver, Unknown, Unsat, make_lit

solver = Solver()
a, b = make_lit(solver.new_var()), make_lit(solver.new_var())
solver.add_clause([a, b])

result = solver.solve([a ^ 1], max_conflicts=10_000)
assert result == Sat((False, True))
```

`solve` returns:

| result          | meaning                                                      |
|-----------------|--------------------------------------------------------------|
| `Sat(model)`    | `model[v]` per variable; `result.value(lit)` for a literal   |
| `Unsat(core)`   | assumptions that already contradict the clauses (not minimal; empty if the clauses alone do) |
| `Unknown(why)`  | `max_conflicts`, `max_decisions`, `max_steps` or the learnt-clause memory ceiling was hit |

**Treat `Unknown` as a failure to prove**, never as `Unsat`. All bounds default
to unbounded; there is no timeout, so pass bounds for untrusted formulas.

If an exception that is not a `SatError` escapes a call (an interrupt, a signal
timeout, out of memory), discard that `Solver`: it may have been stopped half
way through updating its watch lists.

## Proving a property

```python
from coding_adventures_sat_solver import CnfBuilder, Solver, Unsat, negate

c = CnfBuilder(Solver())
tests_pass, approved, deploy = c.new_lit(), c.new_lit(), c.new_lit()
c.add_clause([c.equiv(deploy, c.and_(tests_pass, approved))])

claim = c.implies(deploy, tests_pass)
assert isinstance(c.solver.solve([negate(claim)]), Unsat)  # proved
```

Gates: `and_`, `or_`, `not_`, `implies`, `equiv`, `ite`, plus `true_lit` and
`false_lit`. Operands must already be allocated.

Proofs are about the *encoding*. Check that the constraints themselves are
satisfiable (`solve()` is `Sat`): contradictory constraints prove anything.
No UNSAT certificate is emitted.

## DIMACS

```python
from coding_adventures_sat_solver import parse_dimacs, write_dimacs

formula = parse_dimacs("p cnf 2 1\n1 -2 0\n")
assert write_dimacs(formula) == "p cnf 2 1\n1 -2 0"
```

`DimacsLimits` lowers the ceilings (16 Mi characters, 2^20 variables and
clauses, 2^24 literals). Bad input raises `DimacsError`.

## Bounds and errors

`SolverConfig` lowers the state ceilings. Exceeding one while adding raises
`ResourceLimitError`; bad values raise `LiteralError`. All derive from
`SatError`.

## Heuristics

VSIDS with an indexed heap, phase saving, Luby restarts (base 100), and
deletion of the older half of long learnt clauses once their number passes a
growing threshold.

## Development

```sh
bash BUILD
```
