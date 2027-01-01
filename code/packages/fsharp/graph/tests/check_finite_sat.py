"""Replayable bounded SAT check for the coloring oracle, not F# source proof."""

from itertools import combinations_with_replacement

from z3 import Bool, Solver, sat

# Boolean inequality says each selected edge crosses two colors. A loop
# constrains one Boolean to differ from itself and is therefore unsatisfiable.
# The integer masks below separately try every assignment without Z3 models.
checked = 0
for count in range(5):
    edges = list(combinations_with_replacement(range(count), 2))
    colors = [Bool(f"v{i}") for i in range(count)]
    for mask in range(1 << len(edges)):
        selected = [edge for bit, edge in enumerate(edges) if mask & (1 << bit)]
        solver = Solver()
        for left, right in selected:
            solver.add(colors[left] != colors[right])
        sat_result = solver.check() == sat
        brute_result = any(
            all(bool((assignment >> left) & 1) != bool((assignment >> right) & 1) for left, right in selected)
            for assignment in range(1 << count)
        )
        assert sat_result == brute_result, (count, mask, sat_result, brute_result)
        checked += 1

print(f"finite F# graph color-model SAT equivalence passed: {checked} undirected subsets, n<=4, loops included; no source proof")
