"""Property tests (the repo's own pbt engine), against the brute-force oracle."""

from __future__ import annotations

from coding_adventures_test_bootstrap import pbt
from oracle import brute_force, satisfies

from coding_adventures_sat_solver import (
    CnfFormula,
    Sat,
    Solver,
    SolverConfig,
    Unknown,
    Unsat,
    parse_dimacs,
    write_dimacs,
)

CASES = 1500
# Tiny limits: restarts, rescaling and clause deletion happen constantly.
CHURN = SolverConfig(restart_base=1, learnt_limit=1, var_decay=0.01)


def formulas(max_vars: int = 8, max_clauses: int = 45) -> pbt.Gen:
    """(num_vars, clauses, assumptions) with clauses of 0..4 literals."""

    def for_vars(n: int) -> pbt.Gen:
        lit = pbt.gen_int(0, 2 * n - 1)
        clause = pbt.frequency(
            (1, pbt.gen_list(lit, 0, 1)), (30, pbt.gen_list(lit, 2, 3)),
            (4, pbt.gen_list(lit, 4, 4)),
        )
        return pbt.gen_tuple(
            pbt.gen_constant(n),
            pbt.gen_list(clause, 0, max_clauses),
            pbt.gen_list(lit, 0, 5),
        )

    return pbt.gen_int(1, max_vars).flat_map(for_vars)


def load(n, clauses, config=None) -> Solver:
    solver = Solver(config)
    for _ in range(n):
        solver.new_var()
    for clause in clauses:
        solver.add_clause(clause)
    return solver


def check(gen: pbt.Gen, prop, cases: int = CASES, seed: int = 2026) -> None:
    verdict = pbt.check_property(
        seed, gen, prop, pbt.PbtOptions(num_tests=cases, ci=False)
    )
    assert verdict.passed, (verdict.message, verdict.minimal)
    assert verdict.cases_run == cases


def sound(result, n, clauses, assumptions) -> bool:
    expected = brute_force(n, clauses, assumptions)
    if isinstance(result, Sat):
        return (
            expected
            and len(result.model) == n
            and satisfies(result.model, clauses)
            and all(result.value(a) for a in assumptions)
        )
    assert isinstance(result, Unsat)
    core = result.core
    return (
        not expected
        and len(set(core)) == len(core)
        and set(core) <= set(assumptions)
        and not brute_force(n, clauses, core)  # the core is itself unsat
    )


def test_verdicts_models_and_cores_match_the_oracle() -> None:
    def prop(case) -> bool:
        n, clauses, assumptions = case
        solver = load(n, clauses)
        return all(
            sound(solver.solve(a), n, clauses, a) for a in ([], assumptions, [])
        )

    check(formulas(), prop)


def test_same_under_constant_restarts_and_clause_deletion() -> None:
    def prop(case) -> bool:
        n, clauses, assumptions = case
        solver = load(n, clauses, CHURN)
        return all(
            sound(solver.solve(a), n, clauses, a)
            for a in (assumptions, assumptions[::-1], [])
        )

    check(formulas(), prop, seed=7)


def hard_3sat() -> pbt.Gen:
    """Random 3-SAT near the phase transition: these need real search, so
    learning, backjumping and cores under assumptions are all exercised."""

    def for_vars(n: int) -> pbt.Gen:
        lit = pbt.gen_int(0, 2 * n - 1)
        return pbt.gen_tuple(
            pbt.gen_constant(n),
            pbt.gen_list(pbt.gen_list(lit, 3, 3), 4 * n, 5 * n),
            pbt.gen_list(lit, 0, 4),
        )

    return pbt.gen_int(8, 12).flat_map(for_vars)


def test_hard_instances_match_the_oracle() -> None:
    conflicted = []

    def prop(case) -> bool:
        n, clauses, assumptions = case
        solver = load(n, clauses, CHURN)
        ok = all(
            sound(solver.solve(a), n, clauses, a) for a in (assumptions, [])
        )
        conflicted.append(solver.conflicts > 0)
        return ok

    check(hard_3sat(), prop, cases=250, seed=31)
    assert sum(conflicted) > len(conflicted) // 2  # the test is not vacuous


def test_up_to_16_variables() -> None:
    def prop(case) -> bool:
        n, clauses, assumptions = case
        solver = load(n, clauses, CHURN)
        return sound(solver.solve(assumptions), n, clauses, assumptions)

    check(formulas(16, 80), prop, cases=150, seed=99)


def test_incremental_clauses_match_the_oracle() -> None:
    def prop(case) -> bool:
        n, clauses, assumptions = case
        solver = load(n, [], CHURN)
        added = []
        for clause in clauses:
            solver.add_clause(clause)
            added.append(clause)
            if not sound(solver.solve(assumptions), n, added, assumptions):
                return False
        return True

    check(formulas(6, 20), prop, cases=300, seed=11)


def test_a_bounded_solve_is_right_or_unknown_and_leaves_no_trace() -> None:
    budgets = pbt.gen_tuple(
        pbt.gen_int(0, 6), pbt.gen_int(0, 6), pbt.gen_int(0, 20)
    )

    def prop(case) -> bool:
        (n, clauses, assumptions), (conflicts, decisions, steps) = case
        solver = load(n, clauses, CHURN)
        for budget in (
            {"max_conflicts": conflicts},
            {"max_decisions": decisions},
            {"max_steps": steps},
        ):
            result = solver.solve(assumptions, **budget)
            if not isinstance(result, Unknown) and not sound(
                result, n, clauses, assumptions
            ):
                return False
        return sound(solver.solve(assumptions), n, clauses, assumptions)

    check(pbt.gen_tuple(formulas(), budgets), prop, seed=5)


def test_dimacs_round_trip_preserves_the_formula() -> None:
    def prop(case) -> bool:
        n, clauses, _ = case
        formula = CnfFormula(n, tuple(tuple(c) for c in clauses))
        return parse_dimacs(write_dimacs(formula)) == formula

    check(formulas(16, 30), prop)


def test_negative_control_the_property_harness_can_fail() -> None:
    """A wrong claim ("everything is satisfiable") must be refuted."""
    verdict = pbt.check_property(
        2026,
        formulas(),
        lambda case: isinstance(load(case[0], case[1]).solve(), Sat),
        pbt.PbtOptions(num_tests=CASES, ci=False),
    )
    assert not verdict.passed
