"""Adapter from :class:`.sat.Solver` to ``coding-adventures-sat-solver``.

The encoder writes literals the DIMACS way (``3`` / ``-3``).  The CDCL solver
packs them into one non-negative integer.  This module translates, and passes
on the third answer a bounded solver can give: ``Unknown``, which the prover
never counts as a proof.

The solver is not created here: the caller passes the factory in.
"""

from __future__ import annotations

from collections.abc import Callable

from coding_adventures_sat_solver import Sat as CdclSat
from coding_adventures_sat_solver import SatError, lit_from_dimacs
from coding_adventures_sat_solver import Solver as CdclEngine
from coding_adventures_sat_solver import Unsat as CdclUnsat

from .sat import Cnf, Sat, Unknown, Unsat


class CdclSolver:
    """One fresh engine per question, within three budgets.

    Conflicts alone do not bound the work: a formula can make the solver decide
    and propagate for a long time while rarely conflicting.  So decisions and
    propagation steps are limited too.  Running out of any is ``Unknown``.

    A ``SatError`` (a resource ceiling, or an engine poisoned by an earlier
    interruption) means no answer: it is reported as ``Unknown``, and the
    engine is thrown away.  Anything else is a bug or an interrupt and is left
    to propagate.
    """

    def __init__(
        self,
        new_engine: Callable[[], CdclEngine],
        max_conflicts: int = 100_000,
        max_decisions: int = 1_000_000,
        max_steps: int = 5_000_000,
    ) -> None:
        self.new_engine = new_engine
        self.max_conflicts = max_conflicts
        self.max_decisions = max_decisions
        self.max_steps = max_steps

    def solve(self, cnf: Cnf) -> Sat | Unsat | Unknown:
        try:
            return self._ask(cnf)
        except SatError as problem:
            return Unknown(f"solver error: {type(problem).__name__}")

    def _ask(self, cnf: Cnf) -> Sat | Unsat | Unknown:
        engine = self.new_engine()
        for _ in range(cnf.num_vars):
            engine.new_var()
        for clause in cnf.clauses:
            engine.add_clause([lit_from_dimacs(number) for number in clause])
        answer = engine.solve(
            max_conflicts=self.max_conflicts,
            max_decisions=self.max_decisions,
            max_steps=self.max_steps,
        )
        if isinstance(answer, CdclSat):
            return Sat(dict(enumerate(answer.model, start=1)))
        if isinstance(answer, CdclUnsat):
            return Unsat()
        return Unknown(answer.reason)
