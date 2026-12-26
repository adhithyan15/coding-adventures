"""Variables, literals and three-valued truth.

A *variable* is a dense index ``0, 1, 2, ...``.  A *literal* is a variable or
its negation, packed into one integer (MiniSat's encoding, shared with the
TypeScript and Go ports)::

    literal = 2 * variable + sign          sign = 1 means "negated"

    variable 0:  x0 -> 0    NOT x0 -> 1
    variable 1:  x1 -> 2    NOT x1 -> 3

so negation is flipping the low bit (``lit ^ 1``) and the literal can be used
directly as a list index.  DIMACS writes the same things as ``1 -1 2 -2``
(one-based, sign as a minus).
"""

from __future__ import annotations

from enum import IntEnum

from .errors import LiteralError

#: Largest representable variable index (shared with the other ports).
MAX_VAR = (1 << 30) - 1
#: Exclusive upper bound of packed literals.
MAX_PACKED = 1 << 31


class LBool(IntEnum):
    """Three-valued truth: a variable may not be decided yet."""

    FALSE = -1
    UNDEF = 0
    TRUE = 1


def _check_int(value: object, name: str) -> int:
    # bool is an int subclass; ``True`` as a literal is always a caller bug.
    if type(value) is not int:
        raise LiteralError(f"{name} must be an int, not {type(value).__name__}")
    return value


def check_literal(lit: object) -> int:
    """Return ``lit`` if it is a well-formed packed literal, else raise."""
    value = _check_int(lit, "literal")
    if not 0 <= value < MAX_PACKED:
        # Do not format the value: an enormous int cannot be printed.
        raise LiteralError("literal is outside the packed range [0, 2**31)")
    return value


def make_lit(var: int, negated: bool = False) -> int:
    """The literal for ``var``, negated if asked."""
    index = _check_int(var, "variable")
    if not 0 <= index <= MAX_VAR:
        raise LiteralError("variable is outside [0, 2**30)")
    return (index << 1) | (1 if negated else 0)


def negate(lit: int) -> int:
    """``NOT lit``."""
    return check_literal(lit) ^ 1


def var_of(lit: int) -> int:
    """The variable a literal mentions."""
    return check_literal(lit) >> 1


def is_negated(lit: int) -> bool:
    """True for the negated polarity."""
    return bool(check_literal(lit) & 1)


def lit_to_dimacs(lit: int) -> int:
    """Packed literal to signed one-based DIMACS integer (``1`` is ``x0``)."""
    var = var_of(lit) + 1
    return -var if lit & 1 else var


def lit_from_dimacs(number: int) -> int:
    """Signed one-based DIMACS integer to packed literal."""
    value = _check_int(number, "DIMACS literal")
    if value == 0:
        raise LiteralError("0 terminates a clause; it is not a literal")
    if abs(value) - 1 > MAX_VAR:
        raise LiteralError("DIMACS literal is outside the representable range")
    return make_lit(abs(value) - 1, value < 0)
