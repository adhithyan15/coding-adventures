"""CWE-460 (improper cleanup on a thrown exception): interrupted solvers.

The fault is injected by a test-only *subclass* that raises from the solver's
internal assignment step, which is reached from the middle of watch-list
updates.  Nothing in the package is patched.
"""

from __future__ import annotations

import random

import pytest
from oracle import brute_force

from coding_adventures_sat_solver import (
    CnfBuilder,
    LiteralError,
    ResourceLimitError,
    SatError,
    Solver,
    SolverConfig,
    SolverPoisoned,
    Unsat,
)


class Interrupt(BaseException):
    """Stands in for KeyboardInterrupt, a signal timeout or MemoryError."""


class FaultySolver(Solver):
    """Raises ``fault`` on the ``countdown``-th assignment from now."""

    countdown = 0
    fail_propagate = False
    fault: type[BaseException] = Interrupt

    def _assign(self, lit: int, reason: int) -> None:
        if self.countdown:
            self.countdown -= 1
            if not self.countdown:
                raise self.fault
        super()._assign(lit, reason)

    def _propagate(self, step_limit: int | None) -> int:
        if self.fail_propagate:
            raise self.fault
        return super()._propagate(step_limit)


def every_call(solver: Solver):
    builder = CnfBuilder(solver)
    return [
        solver.solve,
        solver.propagate,
        solver.reset,
        solver.new_var,
        solver.require_capacity,
        lambda: solver.add_clause([0]),
        lambda: solver.value(0),
        lambda: solver.n_vars,
        lambda: solver.n_clauses,
        lambda: solver.okay,
        builder.true_lit,
        lambda: builder.and_(0, 2),
    ]


def assert_refused(solver: FaultySolver | Solver) -> None:
    if isinstance(solver, FaultySolver):  # stop injecting: test the flag alone
        solver.countdown, solver.fail_propagate = 0, False
    for call in every_call(solver):
        with pytest.raises(SolverPoisoned):
            call()


def interrupted_case(seed: int, countdown: int):
    """A random formula, and a solver cut off while solving it (or None)."""
    rng = random.Random(seed)
    n = rng.randint(4, 8)
    clauses = [
        [rng.randrange(2 * n) for _ in range(3)] for _ in range(rng.randint(8, 30))
    ]
    solver = FaultySolver()
    for _ in range(n):
        solver.new_var()
    for clause in clauses:
        solver.add_clause(clause)
    assumptions = [rng.randrange(2 * n)]
    solver.countdown = countdown
    try:
        solver.solve(assumptions)
    except Interrupt:
        return n, clauses, solver
    return None


def test_every_interrupted_solver_refuses_reuse() -> None:
    interrupted = 0
    for seed in range(100):
        for countdown in range(1, 8):
            case = interrupted_case(seed, countdown)
            if case is not None:
                interrupted += 1
                assert_refused(case[2])
    assert interrupted > 200


def test_reuse_would_have_given_a_wrong_unsat() -> None:
    """The hazard is real: a pinned interrupt after which the corrupted solver
    denies a satisfiable formula.  The flag is what prevents that answer."""
    n, clauses, solver = interrupted_case(seed=70, countdown=2)
    assert brute_force(n, clauses)
    with pytest.raises(SolverPoisoned):
        solver.solve()
    # Negative control: lift the flag by hand and the wrong answer appears.
    solver._poisoned = False
    assert solver.solve() == Unsat(())


@pytest.mark.parametrize("fault", [KeyboardInterrupt, MemoryError, RuntimeError])
@pytest.mark.parametrize("method", ["add_clause", "propagate", "solve"])
def test_each_mutating_method_poisons(fault, method) -> None:
    solver = FaultySolver()
    solver.fault = fault
    solver.new_var()
    calls = {
        "add_clause": lambda: solver.add_clause([0]),
        "propagate": solver.propagate,
        "solve": solver.solve,
    }
    if method == "propagate":
        solver.fail_propagate = True
    else:
        solver.countdown = 1
    with pytest.raises(fault):
        calls[method]()
    assert_refused(solver)


def test_a_callers_iterator_raising_also_poisons() -> None:
    def broken():
        yield 0
        raise OSError("source went away")

    solver = Solver()
    with pytest.raises(OSError):
        solver.add_clause(broken())
    assert_refused(solver)


def test_deliberate_refusals_do_not_poison() -> None:
    solver = Solver(SolverConfig(max_vars=1))
    for bad in (
        lambda: solver.add_clause([-1]),
        lambda: solver.solve(max_conflicts=-1),
        lambda: solver.add_clause([0, 2]),
        lambda: solver.value(-1),
    ):
        with pytest.raises((LiteralError, ResourceLimitError)):
            bad()
    assert solver.solve() is not None
    assert issubclass(SolverPoisoned, SatError)
