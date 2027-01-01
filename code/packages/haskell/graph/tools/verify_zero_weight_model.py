"""Bounded SAT sanity check for the test-owned undirected edge-state model.

Run: uv run --no-project --with z3-solver python tools/verify_zero_weight_model.py

This checks the four-vertex model's representation of absence and zero. It
does not execute or prove the Haskell implementation.
"""

from itertools import combinations_with_replacement

from z3 import And, Bool, Datatype, If, Int, IntSort, Not, Or, Solver, sat, unsat

VERTICES = ("A", "B", "C", "D")
PAIRS = tuple(combinations_with_replacement(VERTICES, 2))

edge = Datatype("EdgeObservation")
edge.declare("Absent")
edge.declare("Present", ("weight", IntSort()))
edge = edge.create()

present = {pair: Bool(f"present_{left}_{right}") for pair in PAIRS for left, right in [pair]}
weight = {pair: Int(f"weight_{left}_{right}") for pair in PAIRS for left, right in [pair]}
observed = {pair: If(present[pair], edge.Present(weight[pair]), edge.Absent) for pair in PAIRS}


def check() -> None:
    assert len(PAIRS) == 10
    for pair in PAIRS:
        for is_present in (False, True):
            witness = Solver()
            witness.add(present[pair] == is_present, weight[pair] == 0)
            assert witness.check() == sat

    mismatch = Solver()
    mismatch.add(
        Or(
            *(
                Or(
                    And(present[pair], weight[pair] == 0, observed[pair] == edge.Absent),
                    And(Not(present[pair]), observed[pair] == edge.Present(0)),
                )
                for pair in PAIRS
            )
        )
    )
    assert mismatch.check() == unsat
    print("SAT witnesses: 20; UNSAT absent/zero counterexample: 10 bounded edge slots")


if __name__ == "__main__":
    check()
