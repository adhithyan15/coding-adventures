"""Unit tests for literals, the solver, its bounds and its internals."""

from __future__ import annotations

from itertools import combinations

import pytest
from oracle import satisfies

from coding_adventures_sat_solver import (
    LBool,
    LiteralError,
    Sat,
    Solver,
    SolverConfig,
    Unknown,
    Unsat,
    is_negated,
    lit_from_dimacs,
    lit_to_dimacs,
    make_lit,
    negate,
    var_of,
)
from coding_adventures_sat_solver.heap import VarHeap
from coding_adventures_sat_solver.solver import luby


def L(number: int) -> int:
    return lit_from_dimacs(number)


def build(clauses, config=None) -> Solver:
    solver = Solver(config)
    for clause in clauses:
        solver.add_clause([L(n) for n in clause])
    return solver


def pigeonhole(holes: int) -> list[list[int]]:
    """holes+1 pigeons into holes: famously unsatisfiable."""

    def var(p: int, h: int) -> int:
        return p * holes + h + 1

    clauses = [[var(p, h) for h in range(holes)] for p in range(holes + 1)]
    for h in range(holes):
        for p, q in combinations(range(holes + 1), 2):
            clauses.append([-var(p, h), -var(q, h)])
    return clauses


def queens(n: int) -> list[list[int]]:
    def var(r: int, c: int) -> int:
        return r * n + c + 1

    clauses = [[var(r, c) for c in range(n)] for r in range(n)]
    cells = [(r, c) for r in range(n) for c in range(n)]
    for (r1, c1), (r2, c2) in combinations(cells, 2):
        if r1 == r2 or c1 == c2 or abs(r1 - r2) == abs(c1 - c2):
            clauses.append([-var(r1, c1), -var(r2, c2)])
    return clauses


def test_literal_encoding_round_trips() -> None:
    assert make_lit(3) == 6 and make_lit(3, True) == 7
    assert negate(6) == 7 and var_of(7) == 3
    assert is_negated(7) and not is_negated(6)
    for n in (1, -1, 9, -9):
        assert lit_to_dimacs(lit_from_dimacs(n)) == n


@pytest.mark.parametrize("bad", [-1, 1 << 31, True, 1.0, "1", None])
def test_bad_literals_are_refused(bad) -> None:
    solver = Solver()
    for call in (
        lambda: negate(bad),
        lambda: solver.add_clause([bad]),
        lambda: solver.solve([bad]),
        lambda: solver.value(bad),
    ):
        with pytest.raises(LiteralError):
            call()
    assert solver.n_vars == 0


def test_bad_variables_and_dimacs_literals_are_refused() -> None:
    for bad in (-1, 1 << 30, 1.5):
        with pytest.raises(LiteralError):
            make_lit(bad)
    for bad in (0, (1 << 30) + 1, "3"):
        with pytest.raises(LiteralError):
            lit_from_dimacs(bad)


def test_empty_formula_and_empty_clause() -> None:
    assert Solver().solve() == Sat(())
    solver = Solver()
    assert solver.add_clause([]) is False
    assert solver.solve() == Unsat(())
    assert not solver.okay
    assert solver.add_clause([0]) is False
    assert solver.propagate() is True


def test_units_tautologies_duplicates_and_satisfied_clauses() -> None:
    solver = build([[1], [2, -2], [3, 3, 4], [1, 5]])
    assert solver.value(L(1)) is LBool.TRUE
    assert solver.value(L(-1)) is LBool.FALSE
    assert solver.value(L(2)) is LBool.UNDEF
    assert solver.value(make_lit(99)) is LBool.UNDEF
    assert solver.n_clauses == 1
    assert solver.add_clause([L(-1)]) is False


def test_false_literals_are_dropped_from_later_clauses() -> None:
    solver = build([[1], [-1, 2]])
    assert solver.value(L(2)) is LBool.TRUE


def test_unit_propagation_conflict_on_add() -> None:
    solver = build([[1, 2], [1, -2]])
    assert solver.add_clause([L(-1)]) is False
    assert solver.solve() == Unsat(())


def test_model_values_and_accessor() -> None:
    solver = build([[1, 2], [-1]])
    result = solver.solve()
    assert isinstance(result, Sat)
    assert result.value(L(2)) and result.value(L(-1)) and not result.value(L(1))
    with pytest.raises(LiteralError):
        result.value(make_lit(5))


def test_assumptions_core_and_recovery() -> None:
    solver = build([[-1, 2]])
    result = solver.solve([L(3), L(1), L(-2), L(1)])
    assert isinstance(result, Unsat)
    assert set(result.core) == {L(1), L(-2)} and len(result.core) == 2
    assert solver.okay
    assert isinstance(solver.solve(), Sat)


def test_contradictory_assumptions() -> None:
    assert set(Solver().solve([0, 1]).core) == {0, 1}


def test_assumption_false_at_root_gives_singleton_core() -> None:
    solver = build([[-1]])
    assert solver.solve([L(1)]) == Unsat((L(1),))


def test_assumption_already_true_is_skipped() -> None:
    solver = build([[1], [-2, 3]])
    result = solver.solve([L(1), L(1), L(2)])
    assert isinstance(result, Sat) and result.value(L(3))


def test_conflict_under_assumptions_names_the_culprits() -> None:
    solver = build([[-1, -2, 3], [-1, -2, -3]])
    result = solver.solve([L(4), L(1), L(2)])
    assert isinstance(result, Unsat)
    assert set(result.core) == {L(1), L(2)}


def test_incremental_add_after_sat() -> None:
    solver = build([[1, 2]])
    assert isinstance(solver.solve(), Sat)
    solver.add_clause([L(-1)])
    solver.add_clause([L(-2)])
    assert solver.solve() == Unsat(())
    solver.reset()
    assert solver.solve() == Unsat(())


@pytest.mark.parametrize("holes", [2, 3, 4, 5])
def test_pigeonhole_is_unsat(holes: int) -> None:
    solver = build(pigeonhole(holes))
    assert solver.solve() == Unsat(())
    assert solver.conflicts > 0 and solver.propagations > 0


@pytest.mark.parametrize("n", [4, 6, 8])
def test_queens_is_sat(n: int) -> None:
    clauses = [[L(x) for x in c] for c in queens(n)]
    solver = build(queens(n))
    result = solver.solve()
    assert isinstance(result, Sat) and satisfies(result.model, clauses)


def test_restarts_reduction_and_rescaling_keep_the_answer() -> None:
    config = SolverConfig(restart_base=1, learnt_limit=2, var_decay=0.01)
    solver = build(pigeonhole(5), config)
    before = solver.n_clauses
    assert solver.solve() == Unsat(())
    assert solver.restarts > 0
    assert solver.n_clauses < before + solver.conflicts  # clauses were forgotten
    sat = build(queens(8), config).solve()
    assert isinstance(sat, Sat)
    assert satisfies(sat.model, [[L(x) for x in c] for c in queens(8)])


@pytest.mark.parametrize(
    ("budget", "reason"),
    [
        ({"max_conflicts": 0}, "conflicts"),
        ({"max_conflicts": 3}, "conflicts"),
        ({"max_decisions": 0}, "decisions"),
        ({"max_decisions": 2}, "decisions"),
        ({"max_steps": 0}, "steps"),
        ({"max_steps": 3}, "steps"),
    ],
)
def test_bounds_give_unknown_and_solver_recovers(budget, reason) -> None:
    solver = build(pigeonhole(5))
    # With no root facts a zero step budget first bites on the first guess.
    assert solver.solve(**budget) == Unknown(reason)
    assert solver.solve() == Unsat(())


def test_bounds_do_not_block_answers_that_need_no_search() -> None:
    assert Solver().solve(max_conflicts=0, max_decisions=0, max_steps=0) == Sat(())
    solver = build([[1]])
    assert isinstance(solver.solve(max_decisions=0), Sat)
    assert build([[1], [-1]]).solve(max_conflicts=0) == Unsat(())


@pytest.mark.parametrize("name", ["max_conflicts", "max_decisions", "max_steps"])
@pytest.mark.parametrize("bad", [-1, 1.5, True, "3"])
def test_bad_budgets_are_refused(name: str, bad) -> None:
    with pytest.raises(LiteralError):
        Solver().solve(**{name: bad})


def test_luby_matches_the_published_sequence() -> None:
    assert [luby(i) for i in range(15)] == [1, 1, 2, 1, 1, 2, 4, 1, 1, 2, 1, 1, 2, 4, 8]


def test_heap_pops_in_activity_order() -> None:
    activity = [3.0, 9.0, 1.0, 7.0, 5.0, 8.0]
    heap = VarHeap(activity)
    for var in (0, 1, 2, 3, 4, 5, 1):
        heap.insert(var)
    assert len(heap) == 6
    activity[2] = 100.0
    heap.update(2)
    order = [heap.pop() for _ in range(6)]
    assert order == [2, 1, 5, 3, 4, 0]
    heap.update(2)  # not queued: nothing happens
    assert len(heap) == 0
