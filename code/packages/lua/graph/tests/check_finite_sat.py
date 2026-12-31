from itertools import combinations_with_replacement
from z3 import Bool, Solver, sat

# A graph is two-colorable when each undirected edge crosses colors.  Bool
# inequality states that condition directly, including the impossible u == u
# constraint of a self-loop.  Separately, the integer bit masks below enumerate
# every possible coloring without asking Z3 to enumerate or explain its model.
# This checks the finite mathematical oracle, not the Lua traversal source.
checked = 0
for n in range(5):
    edges = list(combinations_with_replacement(range(n), 2))
    colors = [Bool(f'v{i}') for i in range(n)]
    for mask in range(1 << len(edges)):
        selected = [edge for bit, edge in enumerate(edges) if mask & (1 << bit)]
        solver = Solver()
        for u, v in selected:
            solver.add(colors[u] != colors[v])
        z3_result = solver.check() == sat
        brute_result = any(all(bool((assignment >> u) & 1) != bool((assignment >> v) & 1) for u, v in selected) for assignment in range(1 << n))
        assert z3_result == brute_result, (n, mask, z3_result, brute_result)
        checked += 1
print(f'finite SAT color-model equivalence passed: {checked} undirected edge subsets, n<=4, including loops; no claim about Lua source')
