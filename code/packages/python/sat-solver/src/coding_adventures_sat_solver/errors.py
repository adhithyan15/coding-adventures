"""Typed errors.

Everything this package raises on purpose derives from :class:`SatError`, so a
caller can write one ``except SatError`` and know that any *other* exception is
a bug in the solver rather than bad input.

Two families matter:

* the input is malformed (:class:`LiteralError`, :class:`DimacsError`), or
* the input is well formed but too big (:class:`ResourceLimitError`, and the
  DIMACS flavour of it, :class:`DimacsError`).

Running out of a *search budget* is not an error: ``solve`` returns
``Unknown`` for that.
"""

from __future__ import annotations


class SatError(Exception):
    """Base class of every deliberate error in this package."""


class LiteralError(SatError, ValueError):
    """A literal, variable, budget or option is not a valid value."""


class ResourceLimitError(SatError):
    """Accepting this request would exceed a configured state ceiling."""


class SolverPoisoned(SatError):
    """An earlier call was cut off part way, so this solver cannot be trusted.

    An interrupt, ``MemoryError`` or bug that escapes half way through an
    update can leave the watch lists inconsistent, and an inconsistent solver
    can answer ``Unsat`` for a satisfiable formula.  Discard it.
    """


class DimacsError(SatError, ValueError):
    """DIMACS text is malformed or exceeds a transport limit."""
