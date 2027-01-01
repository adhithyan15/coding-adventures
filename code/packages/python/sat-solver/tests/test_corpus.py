"""Differential check against the shared corpus the Go and TypeScript tests use.

``code/specs/fixtures/sat-cnf-v1/cases.json`` (VER09b section 4).  The digest
and case IDs are pinned here just as they are there.  Reading the fixture is
test code; the library itself never touches files.
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

import pytest
from oracle import brute_force, satisfies

from coding_adventures_sat_solver import (
    Sat,
    Solver,
    Unknown,
    Unsat,
    lit_from_dimacs,
    parse_dimacs,
)

FIXTURE = Path(__file__).parents[4] / "specs/fixtures/sat-cnf-v1/cases.json"
DIGEST = "0bea6fc66d5d407bebba080663a3d128eabf9804cb8d57c06b4955d9e29944a1"
RAW = FIXTURE.read_bytes()
CASES = json.loads(RAW)["cases"]
IDS = [
    "empty_formula_sat",
    "assumption_satisfies_clause",
    "assumption_conflict_with_irrelevant_and_duplicate",
    "nonminimal_but_sound_failed_core",
    "empty_clause_unsat",
    "transport_crlf_comments_spanning_and_multiple_clauses",
    "satlib_terminator_ignores_following_text",
    "negative_zero_terminates_empty_clause",
    "contradictory_assumptions_and_recovery",
    "zero_budget_unknown_then_unbounded_sat",
    "clause_addition_invalidates_model_and_preserves_constraint",
    "unknown_preserves_pending_root_conflict",
    "unknown_public_propagate_root_conflict_is_sticky",
    "known_root_contradiction_clears_core",
]


def signed_clauses(dimacs: str) -> list[list[int]]:
    """Decode the fixture without using the production parser."""
    clauses: list[list[int]] = [[]]
    body = False
    for line in dimacs.splitlines():
        words = line.split()
        if not words or words[0] == "c":
            continue
        if words == ["%"]:
            break
        if words[0] == "p":
            body = True
            continue
        assert body
        for word in words:
            number = int(word)
            if number == 0:
                clauses.append([])
            else:
                clauses[-1].append(2 * (abs(number) - 1) + (number < 0))
    assert clauses.pop() == []
    return clauses


def test_the_corpus_is_the_pinned_one() -> None:
    assert hashlib.sha256(RAW).hexdigest() == DIGEST
    assert [case["id"] for case in CASES] == IDS


@pytest.mark.parametrize("case", CASES, ids=IDS)
def test_shared_case(case: dict) -> None:
    formula = parse_dimacs(case["dimacs"])
    clauses = signed_clauses(case["dimacs"])
    assert [list(c) for c in formula.clauses] == clauses
    solver = Solver()
    for _ in range(formula.num_vars):
        solver.new_var()
    for clause in formula.clauses:
        solver.add_clause(clause)

    for step in case["steps"]:
        op = step["op"]
        if op == "add_clause":
            clause = [lit_from_dimacs(n) for n in step["clause"]]
            clauses.append(clause)
            solver.add_clause(clause)
        elif op == "reset":
            solver.reset()
        elif op == "propagate":
            assert solver.propagate() is step["expect_conflict"]
        else:
            assert op == "solve"
            assumptions = [lit_from_dimacs(n) for n in step["assumptions"]]
            result = solver.solve(assumptions, **step.get("budget", {}))
            expected = {"sat": Sat, "unsat": Unsat, "unknown": Unknown}
            assert type(result) is expected[step["expect"]]
            if isinstance(result, Sat):
                assert len(result.model) == formula.num_vars
                assert satisfies(result.model, clauses)
                assert all(result.value(a) for a in assumptions)
            elif isinstance(result, Unsat):
                assert len(set(result.core)) == len(result.core)
                assert set(result.core) <= set(assumptions)
                assert not brute_force(formula.num_vars, clauses, result.core)
                if "expect_core" in step:
                    wanted = {lit_from_dimacs(n) for n in step["expect_core"]}
                    assert set(result.core) == wanted
