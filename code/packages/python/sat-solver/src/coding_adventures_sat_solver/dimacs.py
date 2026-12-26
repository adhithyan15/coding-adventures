"""DIMACS CNF, the text format SAT tools exchange.

::

    c a comment
    p cnf 3 2          3 variables, 2 clauses
    1 -2 0             (x0 OR NOT x1)
    2 3 0              (x1 OR x2)

Each clause ends with ``0`` and may span lines.  A line holding only ``%``
ends the input (the SATLIB convention).

The reader is strict, and treats the text as hostile: its size, the variable
count, clause count and total literals are all bounded, numbers must be plain
ASCII digits, and every rejection is a :class:`DimacsError`.  Only strings go
in and out; reading files is the caller's business.
"""

from __future__ import annotations

from collections.abc import Iterator
from dataclasses import dataclass
from itertools import islice

from .errors import DimacsError
from .literals import MAX_VAR

_HARD_CHARS = 1 << 24
_HARD_VARS = 1 << 20
_HARD_CLAUSES = 1 << 20
_HARD_LITERALS = 1 << 24
# No accepted number is anywhere near this long; int() itself fails on huge ones.
_MAX_DIGITS = 20
_DIGITS = frozenset("0123456789")


@dataclass(frozen=True)
class CnfFormula:
    """``clauses`` of packed literals over variables ``0 .. num_vars-1``."""

    num_vars: int
    clauses: tuple[tuple[int, ...], ...]


@dataclass(frozen=True)
class DimacsLimits:
    """Transport ceilings; may be lowered, never raised."""

    max_chars: int = _HARD_CHARS
    max_vars: int = _HARD_VARS
    max_clauses: int = _HARD_CLAUSES
    max_literals: int = _HARD_LITERALS

    def __post_init__(self) -> None:
        for name, hard in (
            ("max_chars", _HARD_CHARS),
            ("max_vars", _HARD_VARS),
            ("max_clauses", _HARD_CLAUSES),
            ("max_literals", _HARD_LITERALS),
        ):
            value = getattr(self, name)
            if type(value) is not int or not 0 <= value <= hard:
                raise DimacsError(f"{name} must be an int in [0, {hard}]")


def _number(token: str, line: int, what: str) -> int:
    if not token or len(token) > _MAX_DIGITS or not _DIGITS.issuperset(token):
        raise DimacsError(f"line {line}: malformed {what}")
    return int(token)


def _lines(text: str) -> Iterator[str]:
    start = 0
    while start <= len(text):
        end = text.find("\n", start)
        if end < 0:
            end = len(text)
        yield text[start:end]
        start = end + 1


def _tokens(line: str) -> Iterator[str]:
    """The words of a line, one at a time.

    ``str.split`` would build every word before the first could be checked
    against a limit; a 16 MiB line holds millions of them.
    """
    line = line.replace("\t", " ")
    start = 0
    while start < len(line):
        end = line.find(" ", start)
        if end < 0:
            end = len(line)
        if end > start:
            yield line[start:end]
        start = end + 1


def parse_dimacs(text: str, limits: DimacsLimits | None = None) -> CnfFormula:
    """Parse DIMACS text, or raise :class:`DimacsError`."""
    bounds = limits if limits is not None else DimacsLimits()
    if not isinstance(text, str):
        raise DimacsError("DIMACS input must be a str")
    if len(text) > bounds.max_chars:
        raise DimacsError("input exceeds max_chars")

    header: tuple[int, int] | None = None
    clauses: list[tuple[int, ...]] = []
    clause: list[int] = []
    literals = 0
    for number, raw in enumerate(_lines(text), start=1):
        stripped = raw.strip(" \t\r")
        if not stripped or stripped.startswith("c"):
            continue
        if stripped == "%":
            break
        tokens = _tokens(stripped)
        if header is None:
            tokens = list(islice(tokens, 5))  # a fifth word is already wrong
            if len(tokens) != 4 or tokens[0] != "p" or tokens[1] != "cnf":
                raise DimacsError(f"line {number}: expected 'p cnf <vars> <clauses>'")
            variables = _number(tokens[2], number, "variable count")
            declared = _number(tokens[3], number, "clause count")
            if variables > bounds.max_vars:
                raise DimacsError(f"line {number}: variable count exceeds max_vars")
            if declared > bounds.max_clauses:
                raise DimacsError(f"line {number}: clause count exceeds max_clauses")
            header = (variables, declared)
            continue
        for token in tokens:
            negative = token.startswith("-")
            value = _number(token[1:] if negative else token, number, "literal")
            if value == 0:
                if len(clauses) == header[1]:
                    raise DimacsError(f"line {number}: more clauses than declared")
                clauses.append(tuple(clause))
                clause = []
                continue
            if value > header[0]:
                raise DimacsError(f"line {number}: literal out of range")
            literals += 1
            if literals > bounds.max_literals:
                raise DimacsError(f"line {number}: input exceeds max_literals")
            clause.append(2 * (value - 1) + negative)

    if header is None:
        raise DimacsError("missing 'p cnf' header")
    if clause:
        raise DimacsError("last clause is not terminated by 0")
    if len(clauses) != header[1]:
        raise DimacsError("fewer clauses than declared")
    return CnfFormula(header[0], tuple(clauses))


def write_dimacs(formula: CnfFormula) -> str:
    """Canonical text: header, one clause per line, no trailing newline."""
    variables = formula.num_vars
    if type(variables) is not int or not 0 <= variables <= MAX_VAR + 1:
        raise DimacsError("num_vars is out of range")
    lines = [f"p cnf {variables} {len(formula.clauses)}"]
    for clause in formula.clauses:
        words = []
        for lit in clause:
            if type(lit) is not int or not 0 <= lit < 2 * variables:
                raise DimacsError("clause literal is outside the declared variables")
            words.append(f"{'-' if lit & 1 else ''}{(lit >> 1) + 1}")
        lines.append(" ".join(words) + " 0")
    return "\n".join(lines)
