"""Two-color an undirected Graph without recursive traversal.

Every edge of a bipartite graph joins opposite colors. A fresh queue for each
uncolored root covers disconnected components as well as isolated nodes.
Graph.neighbors reports edge *presence*, including zero-weight matrix cells.
"""

from __future__ import annotations

from collections import deque

from graph.graph import Graph


def is_bipartite[T](graph: Graph[T]) -> bool:
    """Return whether every component of ``graph`` admits a two-coloring.

    The empty graph is bipartite. A self-loop cannot have opposite endpoint
    colors and therefore returns ``False``. This function does not mutate
    ``graph`` and does not promise any iteration order or witness coloring.
    """
    colors: dict[T, bool] = {}

    for root in graph.nodes():
        if root in colors:
            continue
        colors[root] = False
        queue: deque[T] = deque([root])

        while queue:
            node = queue.popleft()
            color = colors[node]
            # Every queued label came from nodes() or neighbors(). Membership
            # in colors, rather than a None sentinel, permits None labels.
            for neighbor in graph.neighbors(node):
                if neighbor in colors:
                    if colors[neighbor] == color:
                        return False
                else:
                    colors[neighbor] = not color
                    queue.append(neighbor)

    return True
