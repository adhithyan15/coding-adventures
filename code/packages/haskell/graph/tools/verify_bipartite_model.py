"""Finite SAT sanity check of the test-owned undirected two-color oracle.

This checks presence masks on up to four vertices. It does not execute or prove
Graph.hs; the Haskell test suite connects that independent oracle to the API.
"""

from itertools import combinations_with_replacement

from z3 import Bool, Solver, sat, unsat


def all_edges(count: int) -> list[tuple[int, int]]:
    return list(combinations_with_replacement(range(count), 2))


def brute_force(count: int, edges: list[tuple[int, int]]) -> bool:
    return any(
        all(((assignment >> left) & 1) != ((assignment >> right) & 1) for left, right in edges)
        for assignment in range(1 << count)
    )


def check() -> None:
    checked = 0
    rejected = 0
    for count in range(5):
        candidates = all_edges(count)
        colors = [Bool(f"color_{count}_{index}") for index in range(count)]
        for mask in range(1 << len(candidates)):
            edges = [edge for index, edge in enumerate(candidates) if mask & (1 << index)]
            solver = Solver()
            for left, right in edges:
                solver.add(colors[left] != colors[right])
            result = solver.check()
            if result not in (sat, unsat):
                raise AssertionError(f"SAT solver returned {result}: n={count} mask={mask}")
            actual = result == sat
            expected = brute_force(count, edges)
            if actual != expected:
                raise AssertionError(f"oracle/SAT mismatch: n={count} mask={mask}")
            checked += 1
            rejected += not actual
    assert checked == 1099, checked
    assert rejected > 0
    print(f"checked {checked} presence masks; {rejected} non-bipartite")


if __name__ == "__main__":
    check()
