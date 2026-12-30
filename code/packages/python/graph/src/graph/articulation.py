"""Iterative articulation-point query for an undirected Graph."""

from __future__ import annotations

from collections.abc import Iterator
from dataclasses import dataclass

from graph.graph import Graph


@dataclass(slots=True)
class _Frame[T]:
    node: T
    neighbors: Iterator[T]
    children: int = 0


def _same_label[T](left: T, right: T) -> bool:
    """Match dictionary key semantics even for a label such as NaN."""
    return left is right or left == right


def articulation_points[T](graph: Graph[T]) -> frozenset[T]:
    """Return vertices whose deletion increases the component count.

    The result is unordered and uses the graph's hash/equality label semantics.
    Self-loops do not create a cut vertex; present zero-weight edges count.
    """
    discovery: dict[T, int] = {}
    low: dict[T, int] = {}
    parent: dict[T, T] = {}
    cuts: set[T] = set()
    tick = 0

    for root in graph.nodes():
        if root in discovery:
            continue
        discovery[root] = low[root] = tick
        tick += 1
        stack = [_Frame(root, iter(graph.neighbors(root)))]

        while stack:
            frame = stack[-1]
            node = frame.node
            try:
                neighbor = next(frame.neighbors)
            except StopIteration:
                stack.pop()
                if node in parent:
                    predecessor = parent[node]
                    low[predecessor] = min(low[predecessor], low[node])
                    if predecessor in parent and low[node] >= discovery[predecessor]:
                        cuts.add(predecessor)
                elif frame.children > 1:
                    cuts.add(node)
                continue

            if _same_label(neighbor, node):
                continue
            if neighbor not in discovery:
                parent[neighbor] = node
                frame.children += 1
                discovery[neighbor] = low[neighbor] = tick
                tick += 1
                stack.append(_Frame(neighbor, iter(graph.neighbors(neighbor))))
            elif node not in parent or not _same_label(neighbor, parent[node]):
                low[node] = min(low[node], discovery[neighbor])

    return frozenset(cuts)
