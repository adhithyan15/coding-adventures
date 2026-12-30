"""
graph — DT00: Undirected Graph
===============================

The foundation of the entire DT data-structure series.

Public API::

    from graph import Graph, GraphRepr
    from graph import bfs, dfs, is_connected, connected_components
    from graph import has_cycle, shortest_path, minimum_spanning_tree, bridges
"""

from graph.algorithms import (
    MinimumSpanningForest,
    bfs,
    bridges,
    connected_components,
    dfs,
    has_cycle,
    is_connected,
    minimum_spanning_forest,
    minimum_spanning_tree,
    shortest_path,
)
from graph.graph import Graph, GraphRepr, PropertyBag, PropertyValue

__version__ = "0.1.0"

__all__ = [
    "Graph",
    "GraphRepr",
    "MinimumSpanningForest",
    "PropertyBag",
    "PropertyValue",
    "bfs",
    "bridges",
    "connected_components",
    "dfs",
    "has_cycle",
    "is_connected",
    "minimum_spanning_tree",
    "minimum_spanning_forest",
    "shortest_path",
]
