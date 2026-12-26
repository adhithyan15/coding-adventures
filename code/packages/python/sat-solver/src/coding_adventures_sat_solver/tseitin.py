"""Tseitin gates: circuits to clauses.

A SAT solver only understands clauses.  Multiplying a formula out into clauses
can blow up exponentially, so instead each gate gets a fresh variable ``out``
plus a few clauses saying "``out`` equals the gate of its inputs"
(Tseitin, 1968).  Size stays linear.

    gate            clauses
    out = a AND b   (out | ~a | ~b) (~out | a) (~out | b)
    out = a OR b    (~out | a | b)  (out | ~a) (out | ~b)
    out = a == b    (~out|~a|b) (~out|a|~b) (out|a|b) (out|~a|~b)
    out = c?t:e     (~c|~t|out) (~c|t|~out) (c|~e|out) (c|e|~out)
    NOT a           no new variable: just the other literal
    a -> b          (~a) OR b

The constraints run both ways, so a gate output can be used positively or
negated.

To *prove* that a property holds of a model: encode the model, then ``solve``
with the assumption that the property is false.  ``Unsat`` means no
counterexample exists; ``Sat`` gives one.
"""

from __future__ import annotations

from collections.abc import Iterable

from .errors import LiteralError
from .literals import check_literal
from .solver import Solver


class CnfBuilder:
    """Adds gates to an injected :class:`Solver`."""

    def __init__(self, solver: Solver) -> None:
        self.solver = solver

    def new_lit(self) -> int:
        """A fresh, unconstrained positive literal."""
        return 2 * self.solver.new_var()

    def add_clause(self, literals: Iterable[int]) -> bool:
        return self.solver.add_clause(literals)

    def true_lit(self) -> int:
        """A literal fixed to true."""
        self.solver.require_capacity(1, 1, 1)
        lit = self.new_lit()
        self.add_clause((lit,))
        return lit

    def false_lit(self) -> int:
        """A literal fixed to false."""
        return self.true_lit() ^ 1

    def _operand(self, lit: int) -> int:
        # An operand must exist already.  Otherwise the gate's new output could
        # be given the very variable index the operand names.
        check_literal(lit)
        if lit >> 1 >= self.solver.n_vars:
            raise LiteralError("gate operand names a variable not yet allocated")
        return lit

    def _gate_output(self, clauses: int, literals: int) -> int:
        self.solver.require_capacity(1, clauses, literals)
        return self.new_lit()

    def and_(self, a: int, b: int) -> int:
        self._operand(a)
        self._operand(b)
        out = self._gate_output(3, 7)
        self.add_clause((out, a ^ 1, b ^ 1))
        self.add_clause((out ^ 1, a))
        self.add_clause((out ^ 1, b))
        return out

    def or_(self, a: int, b: int) -> int:
        self._operand(a)
        self._operand(b)
        out = self._gate_output(3, 7)
        self.add_clause((out ^ 1, a, b))
        self.add_clause((out, a ^ 1))
        self.add_clause((out, b ^ 1))
        return out

    def not_(self, a: int) -> int:
        return self._operand(a) ^ 1

    def implies(self, a: int, b: int) -> int:
        return self.or_(self.not_(a), b)

    def equiv(self, a: int, b: int) -> int:
        self._operand(a)
        self._operand(b)
        out = self._gate_output(4, 12)
        self.add_clause((out ^ 1, a ^ 1, b))
        self.add_clause((out ^ 1, a, b ^ 1))
        self.add_clause((out, a, b))
        self.add_clause((out, a ^ 1, b ^ 1))
        return out

    def ite(self, condition: int, then: int, otherwise: int) -> int:
        """``then`` if ``condition`` else ``otherwise``."""
        self._operand(condition)
        self._operand(then)
        self._operand(otherwise)
        out = self._gate_output(4, 12)
        self.add_clause((condition ^ 1, then ^ 1, out))
        self.add_clause((condition ^ 1, then, out ^ 1))
        self.add_clause((condition, otherwise ^ 1, out))
        self.add_clause((condition, otherwise, out ^ 1))
        return out
