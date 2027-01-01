"""Finite SAT sanity check of an independent undirected cycle oracle.

The 1,099 loop-inclusive presence masks on up to four vertices are checked.
This checks the test model, not the Haskell source and not larger graphs.
"""

from itertools import combinations_with_replacement

from z3 import AtLeast, Bool, BoolVal, Or, Solver, sat, unsat


def edge_slots(count: int) -> list[tuple[int, int]]:
    return list(combinations_with_replacement(range(count), 2))


def union_find_cycle(count: int, selected: list[tuple[int, int]]) -> bool:
    parents = list(range(count))

    def root(vertex: int) -> int:
        while parents[vertex] != vertex:
            vertex = parents[vertex]
        return vertex

    for left, right in selected:
        left_root = root(left)
        right_root = root(right)
        if left_root == right_root:
            return True
        parents[left_root] = right_root
    return False


def check() -> None:
    checked = 0
    cyclic = 0
    for count in range(5):
        slots = edge_slots(count)
        edges = [Bool(f"edge_{count}_{index}") for index in range(len(slots))]
        witnesses = []
        for subset in range(1, 1 << count):
            size = subset.bit_count()
            induced = [
                edges[index]
                for index, (left, right) in enumerate(slots)
                if subset & (1 << left) and subset & (1 << right)
            ]
            if len(induced) >= size:
                witnesses.append(AtLeast(*induced, size))
        cycle_formula = Or(witnesses) if witnesses else BoolVal(False)

        for mask in range(1 << len(slots)):
            selected = [edge for index, edge in enumerate(slots) if mask & (1 << index)]
            solver = Solver()
            solver.add(cycle_formula)
            for index, edge in enumerate(edges):
                solver.add(edge == bool(mask & (1 << index)))
            result = solver.check()
            if result not in (sat, unsat):
                raise AssertionError(f"SAT solver returned {result}: n={count} mask={mask}")
            actual = result == sat
            expected = union_find_cycle(count, selected)
            if actual != expected:
                raise AssertionError(f"cycle oracle/SAT mismatch: n={count} mask={mask}")
            checked += 1
            cyclic += actual
    assert checked == 1099, checked
    assert cyclic > 0
    print(f"checked {checked} presence masks; {cyclic} cyclic")


if __name__ == "__main__":
    check()
