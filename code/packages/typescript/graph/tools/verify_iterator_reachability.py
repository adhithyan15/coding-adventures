"""Bounded SMT cross-check for the iterator test model's reachable sets.

This proves a finite graph identity for at most four vertices. It does not
execute TypeScript, establish traversal order, or prove unbounded behavior.
"""

from itertools import pairwise, permutations

from z3 import And, Bool, BoolVal, Not, Or, Solver, Xor, sat, unsat


def edge(edges: dict[tuple[int, int], object], left: int, right: int):
    return edges[min(left, right), max(left, right)]


def propagation_reaches(edges: dict[tuple[int, int], object], size: int, start: int, end: int):
    reached = [BoolVal(node == start) for node in range(size)]
    for _ in range(max(0, size - 1)):
        reached = [
            Or(reached[node], *(And(reached[other], edge(edges, node, other)) for other in range(size)))
            for node in range(size)
        ]
    return reached[end]


def simple_path_reaches(edges: dict[tuple[int, int], object], size: int, start: int, end: int):
    if start == end:
        return BoolVal(True)
    intermediate = [node for node in range(size) if node not in (start, end)]
    paths = []
    for length in range(len(intermediate) + 1):
        for middle in permutations(intermediate, length):
            vertices = (start, *middle, end)
            paths.append(And(*(edge(edges, left, right) for left, right in pairwise(vertices))))
    return Or(*paths)


def main() -> None:
    checked = 0
    masks = 0
    for size in range(5):
        slots = size * (size + 1) // 2
        masks += 1 << slots
        edges = {(left, right): Bool(f"e_{size}_{left}_{right}") for left in range(size) for right in range(left, size)}
        for start in range(size):
            for end in range(size):
                solver = Solver()
                solver.add(Xor(
                    propagation_reaches(edges, size, start, end),
                    simple_path_reaches(edges, size, start, end),
                ))
                result = solver.check()
                if result != unsat:
                    raise AssertionError(f"n={size}, {start}->{end}: expected unsat, got {result}")
                checked += 1

    # A deliberately inverted answer must be rejected by the same check.
    one_edge = {(0, 0): Bool("loop_0"), (0, 1): Bool("link"), (1, 1): Bool("loop_1")}
    wrong = Solver()
    wrong.add(Xor(propagation_reaches(one_edge, 2, 0, 1), Not(one_edge[0, 1])))
    if wrong.check() != sat:
        raise AssertionError("wrong-answer control was not detected")
    assert masks == 1099
    print(f"UNSAT for {checked} reachability equivalences covering {masks} masks (n=0..4); wrong-answer SAT")


if __name__ == "__main__":
    main()
