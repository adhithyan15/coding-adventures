#!/usr/bin/env python3
"""Cross-check a finite union partition oracle with SMT closure equations.

This encodes only four abstract element identities and six unordered union
choices. It does not execute or prove the TypeScript DisjointSet implementation.
Run with z3-solver==4.15.4.0 from requirements-verification.txt.
"""

from itertools import combinations

from z3 import Bool, BoolVal, Or, Solver, Xor, sat, unsat

NODES = range(4)
EDGES = list(combinations(NODES, 2))


def model(mask: int) -> list[set[int]]:
    """Own a simple list of sets; union never inspects SMT variables."""
    groups = [{node} for node in NODES]
    for bit, (left, right) in enumerate(EDGES):
        if not (mask & (1 << bit)):
            continue
        first = next(group for group in groups if left in group)
        second = next(group for group in groups if right in group)
        if first is not second:
            first.update(second)
            groups.remove(second)
    return groups


def check_mask(mask: int) -> None:
    """An added union joins precisely the two old equivalence classes."""
    connected = [
        [[Bool(f"m{mask}_s{step}_i{left}_j{right}") for right in NODES]
         for left in NODES]
        for step in range(len(EDGES) + 1)
    ]
    solver = Solver()
    for left in NODES:
        for right in NODES:
            solver.add(connected[0][left][right] == BoolVal(left == right))
    for bit, (a, b) in enumerate(EDGES):
        before, after = connected[bit], connected[bit + 1]
        for left in NODES:
            for right in NODES:
                closure = Or(
                    before[left][right],
                    before[left][a] & before[b][right],
                    before[left][b] & before[a][right],
                )
                solver.add(
                    after[left][right]
                    == (closure if mask & (1 << bit) else before[left][right])
                )
    groups = model(mask)
    def expected(left: int, right: int) -> bool:
        return any(left in group and right in group for group in groups)
    solver.push()
    solver.add(Or(*[
        Xor(connected[-1][left][right], BoolVal(expected(left, right)))
        for left in NODES for right in NODES
    ]))
    verdict = solver.check()
    if verdict != unsat:
        raise AssertionError(f"mask {mask}: oracle mismatch or unknown ({verdict})")
    solver.pop()
    if mask == 0:
        # Fabricate a wrong answer (two distinct singletons connected). The
        # same encoding must expose the disagreement as satisfiable.
        solver.add(Xor(connected[-1][0][1], BoolVal(True)))
        if solver.check() != sat:
            raise AssertionError("wrong-answer control was not detected")


if __name__ == "__main__":
    for mask in range(1 << len(EDGES)):
        check_mask(mask)
    print(f"SAT oracle cross-check: {1 << len(EDGES)} four-node masks; wrong-answer control passed")
