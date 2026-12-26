"""A CDCL SAT solver with Tseitin gates and DIMACS transport (VER09e).

>>> from coding_adventures_sat_solver import Solver, Sat, make_lit
>>> solver = Solver()
>>> solver.add_clause([make_lit(0), make_lit(1)])
True
>>> solver.solve([make_lit(0, negated=True)])
Sat(model=(False, True))
"""

from .dimacs import CnfFormula, DimacsLimits, parse_dimacs, write_dimacs
from .errors import (
    DimacsError,
    LiteralError,
    ResourceLimitError,
    SatError,
    SolverPoisoned,
)
from .literals import (
    LBool,
    is_negated,
    lit_from_dimacs,
    lit_to_dimacs,
    make_lit,
    negate,
    var_of,
)
from .solver import Sat, Solver, SolverConfig, SolveResult, Unknown, Unsat
from .tseitin import CnfBuilder

__all__ = [
    "CnfBuilder",
    "CnfFormula",
    "DimacsError",
    "DimacsLimits",
    "LBool",
    "LiteralError",
    "ResourceLimitError",
    "Sat",
    "SatError",
    "SolveResult",
    "Solver",
    "SolverConfig",
    "SolverPoisoned",
    "Unknown",
    "Unsat",
    "is_negated",
    "lit_from_dimacs",
    "lit_to_dimacs",
    "make_lit",
    "negate",
    "parse_dimacs",
    "var_of",
    "write_dimacs",
]
