"""Fault tests: hostile sizes and hostile values, labelled by CWE."""

from __future__ import annotations

import tracemalloc
from itertools import count

import pytest

from coding_adventures_sat_solver import (
    DimacsError,
    DimacsLimits,
    LiteralError,
    ResourceLimitError,
    Sat,
    SatError,
    Solver,
    SolverConfig,
    Unknown,
    Unsat,
    parse_dimacs,
)


@pytest.mark.parametrize(
    ("limits", "text"),
    [
        (DimacsLimits(max_chars=5), "p cnf 0 0"),
        (DimacsLimits(max_vars=1), "p cnf 2 0"),
        (DimacsLimits(max_clauses=1), "p cnf 1 2\n1 0 1 0"),
        (DimacsLimits(max_literals=1), "p cnf 2 1\n1 2 0"),
    ],
)
def test_cwe_400_dimacs_limits(limits, text) -> None:
    parse_dimacs(text)  # fine with the defaults
    with pytest.raises(DimacsError):
        parse_dimacs(text, limits)


@pytest.mark.parametrize(
    "text",
    ["p cnf 1 1\n" + "1 " * 500_000 + "0", "p cnf 1 1 " + "x " * 500_000],
    ids=["clause-line", "header-line"],
)
def test_cwe_400_a_long_line_is_refused_while_tokenising(text) -> None:
    """The limit must bite before the line is turned into a list of words
    (that list alone would be some thirty times the size of the text)."""
    limits = DimacsLimits(max_literals=10)
    tracemalloc.start()
    try:
        with pytest.raises(DimacsError):
            parse_dimacs(text, limits)
        peak = tracemalloc.get_traced_memory()[1]
    finally:
        tracemalloc.stop()
    assert peak < 5 * len(text)


def test_cwe_770_header_counts_do_not_allocate() -> None:
    with pytest.raises(DimacsError):
        parse_dimacs("p cnf 1 999999999999\n")
    with pytest.raises(DimacsError):
        parse_dimacs("p cnf 999999999999 1\n")


@pytest.mark.parametrize("name", ["max_chars", "max_vars", "max_clauses"])
@pytest.mark.parametrize("bad", [-1, 1 << 40, 1.0, True])
def test_cwe_20_dimacs_limits_cannot_be_raised(name, bad) -> None:
    with pytest.raises(DimacsError):
        DimacsLimits(**{name: bad})


@pytest.mark.parametrize("bad", [None, b"p cnf 0 0", 7])
def test_cwe_20_non_string_input(bad) -> None:
    with pytest.raises(DimacsError):
        parse_dimacs(bad)


@pytest.mark.parametrize(
    "options",
    [
        {"max_vars": -1},
        {"max_vars": (1 << 20) + 1},
        {"max_clauses": 0},
        {"max_input_literals": 1 << 25},
        {"max_stored_literals": None},
        {"restart_base": 0},
        {"learnt_limit": 0},
        {"var_decay": 0.0},
        {"var_decay": 1.5},
        {"var_decay": 1},
    ],
)
def test_cwe_20_solver_config(options) -> None:
    with pytest.raises(LiteralError):
        SolverConfig(**options)


def test_cwe_770_variable_ceiling_is_checked_before_growth() -> None:
    solver = Solver(SolverConfig(max_vars=2))
    with pytest.raises(ResourceLimitError):
        solver.add_clause([0, 2000000])
    with pytest.raises(ResourceLimitError):
        solver.solve([2000000])
    assert solver.n_vars == 0
    solver.new_var()
    solver.new_var()
    with pytest.raises(ResourceLimitError):
        solver.new_var()


@pytest.mark.parametrize(
    "config",
    [
        SolverConfig(max_clauses=1),
        SolverConfig(max_input_literals=3),
        SolverConfig(max_stored_literals=3),
    ],
)
def test_cwe_770_clause_and_literal_ceilings(config) -> None:
    solver = Solver(config)
    solver.add_clause([0, 2])
    with pytest.raises(ResourceLimitError):
        solver.add_clause([0, 4])
    assert (solver.n_vars, solver.n_clauses) == (2, 1)


def test_cwe_835_endless_iterators_are_cut_off() -> None:
    solver = Solver(SolverConfig(max_input_literals=10))
    with pytest.raises(ResourceLimitError):
        solver.add_clause(2 * n for n in count())
    with pytest.raises(ResourceLimitError):
        solver.solve(0 for _ in count())
    assert solver.n_vars == 0


def test_cwe_400_learnt_clause_memory_gives_unknown_not_a_guess() -> None:
    # Room for the input but for almost nothing learnt.
    holes = 4
    clauses = [
        [2 * (p * holes + h) for h in range(holes)] for p in range(holes + 1)
    ]
    for h in range(holes):
        for p in range(holes + 1):
            for q in range(p + 1, holes + 1):
                clauses.append([2 * (p * holes + h) + 1, 2 * (q * holes + h) + 1])
    size = sum(map(len, clauses))
    results = set()
    for spare in (0, 3, 6, 12, 10_000):
        solver = Solver(
            SolverConfig(max_stored_literals=size + spare, learnt_limit=10_000)
        )
        for clause in clauses:
            solver.add_clause(clause)
        result = solver.solve()
        results.add(result)
        assert result in (Unknown("memory"), Unsat(()))
    assert results == {Unknown("memory"), Unsat(())}


def test_every_deliberate_error_is_a_sat_error() -> None:
    for error in (DimacsError, LiteralError, ResourceLimitError):
        assert issubclass(error, SatError)
    assert isinstance(Solver().solve(), Sat)
