"""The polynomial bridge, as a collaborator the solvers can be handed.

``cas_solve`` sits below ``symbolic_vm`` in the stack, yet two of its solvers
need one thing from it: a way to read an expression as a rational function.
That one function is the whole contract::

    to_rational(expr, var) -> (numerator, denominator) | None

Both halves are tuples of ``Fraction`` coefficients in *ascending* degree, so
``2x + 3`` is ``((3, 2), (1,))``.  ``None`` means "I cannot read this".

The solvers take it as an argument.  Passing nothing gets
:func:`default_to_rational`, which uses the real ``symbolic_vm`` when it is
installed.
"""

from __future__ import annotations

from collections.abc import Callable
from fractions import Fraction

from symbolic_ir import IRNode, IRSymbol

RationalForm = tuple[tuple[Fraction, ...], tuple[Fraction, ...]]
ToRational = Callable[[IRNode, IRSymbol], RationalForm | None]


def default_to_rational(expr: IRNode, var: IRSymbol) -> RationalForm | None:
    """``symbolic_vm``'s ``to_rational``, or ``None`` when it is not installed."""
    # Imported here to avoid a circular dependency at module load time.
    try:
        from symbolic_vm.polynomial_bridge import to_rational
    except ImportError:
        return None
    return to_rational(expr, var)
