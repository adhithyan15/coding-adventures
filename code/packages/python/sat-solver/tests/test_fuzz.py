"""Fuzzing: only typed errors, and bounds are always respected."""

from __future__ import annotations

from coding_adventures_test_bootstrap import fuzz
from oracle import brute_force, satisfies

from coding_adventures_sat_solver import (
    DimacsError,
    DimacsLimits,
    ResourceLimitError,
    Sat,
    SatError,
    Solver,
    SolverConfig,
    Unknown,
    Unsat,
    parse_dimacs,
    write_dimacs,
)

LIMITS = DimacsLimits(max_vars=64, max_clauses=64, max_literals=256)
SEEDS = [
    b"p cnf 2 2\n1 2 0\n-1 0\n",
    b"c x\np cnf 3 1\n1 -2\n3 0\n%\n",
    b"p cnf 0 1\n-0\n",
    b"p cnf 99999 1\n",
]


def parse_target(data: bytes) -> None:
    try:
        formula = parse_dimacs(data.decode("utf-8", errors="replace"), LIMITS)
    except DimacsError:
        return
    assert parse_dimacs(write_dimacs(formula), LIMITS) == formula


def solver_target(data: bytes) -> None:
    """Bytes drive a session: budgets, then clauses of packed literals."""
    if len(data) < 4:
        return
    conflicts, decisions, steps = data[0] % 8, data[1] % 8, data[2] % 32
    solver = Solver(
        SolverConfig(
            max_vars=8,
            max_clauses=24,
            max_stored_literals=64 + data[3] % 64,
            restart_base=1,
            learnt_limit=1,
        )
    )
    accepted: list[list[int]] = []
    clause: list[int] = []
    for byte in data[4:]:
        if byte < 40:
            try:
                solver.add_clause(clause)
                accepted.append(clause)
            except ResourceLimitError:
                pass
            clause = []
        else:
            clause.append(byte % 20)  # variables 8 and 9 exceed the ceiling
    assumptions = [x % 16 for x in data[4:7]]
    try:
        before = (solver.propagations, solver.conflicts, solver.decisions)
        result = solver.solve(
            assumptions,
            max_conflicts=conflicts,
            max_decisions=decisions,
            max_steps=steps,
        )
        assert solver.propagations - before[0] <= steps
        assert solver.conflicts - before[1] <= conflicts
        assert solver.decisions - before[2] <= decisions
        check(solver, result, accepted, assumptions)
        check(solver, solver.solve(assumptions), accepted, assumptions)
    except SatError:
        pass


def check(solver, result, clauses, assumptions) -> None:
    if isinstance(result, Sat):
        assert satisfies(result.model, clauses)
        assert all(result.value(a) for a in assumptions)
    elif isinstance(result, Unsat):
        assert not brute_force(solver.n_vars, clauses, result.core)
        assert set(result.core) <= set(assumptions)
    else:
        assert isinstance(result, Unknown)


def test_fuzz_dimacs_parser() -> None:
    report = fuzz.fuzz_function(
        parse_target,
        SEEDS,
        fuzz.FuzzOptions(max_iterations=20_000, seed=1, max_input_len=256),
    )
    assert report.is_clean, fuzz.tap_failures(report, "dimacs")


def test_fuzz_solver_sessions() -> None:
    report = fuzz.fuzz_function(
        solver_target,
        [bytes([7, 7, 31, 9, 40, 42, 0, 41, 0]), bytes([1, 1, 1, 0]) + b"(-/0" * 8],
        fuzz.FuzzOptions(max_iterations=8_000, seed=2, max_input_len=128),
        step_budget=5_000_000,
    )
    assert report.is_clean, fuzz.tap_failures(report, "solver")
