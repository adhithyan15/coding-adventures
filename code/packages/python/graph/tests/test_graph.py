"""
test_graph.py — Tests for DT00: Undirected Graph
==================================================

Each test class targets one cohesive area of the Graph API.
Tests run on BOTH internal representations (adjacency list and adjacency
matrix) using the ``graph_factory`` fixture, so every assertion is verified
twice with zero code duplication.

Coverage targets: 95%+
"""

from __future__ import annotations

import itertools
import math
import os
import re
import subprocess
import sys
import textwrap
from collections.abc import Callable, Iterator, Sequence
from contextlib import contextmanager
from pathlib import Path
from typing import Any, cast

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from graph import (
    Graph,
    GraphRepr,
    MinimumSpanningForest,
    bfs,
    connected_components,
    dfs,
    has_cycle,
    is_connected,
    minimum_spanning_forest,
    minimum_spanning_tree,
    shortest_path,
)

# ---------------------------------------------------------------------------
# Fixtures & test-bootstrap helpers
# ---------------------------------------------------------------------------


def _parametrize(
    argname: str, values: Sequence[GraphRepr]
) -> Callable[[Callable[..., None]], Callable[..., None]]:
    def _decorator(fn: Callable[..., None]) -> Callable[..., None]:
        fn._param_cases = (argname, list(values))  # type: ignore[attr-defined]
        return fn

    return _decorator


@contextmanager
def _raises(exc_type: type[BaseException], match: str | None = None) -> Iterator[None]:
    try:
        yield
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def _approx(expected: float, rel: float = 1e-6, abs_tol: float = 1e-12) -> object:
    class _Approx:
        def __eq__(self, other: object) -> bool:
            if not isinstance(other, int | float):
                return False
            return math.isclose(float(other), expected, rel_tol=rel, abs_tol=abs_tol)

    return _Approx()


def make_graph(repr: GraphRepr = GraphRepr.ADJACENCY_LIST) -> Graph[str]:
    """Helper: build a city graph for tests.

    London —300— Paris
       |               |
      520             878
       |               |
    Amsterdam —655— Berlin
       |
      180
       |
    Brussels
    """
    g: Graph[str] = Graph(repr=repr)
    g.add_edge("London", "Paris", weight=300)
    g.add_edge("London", "Amsterdam", weight=520)
    g.add_edge("Paris", "Berlin", weight=878)
    g.add_edge("Amsterdam", "Berlin", weight=655)
    g.add_edge("Amsterdam", "Brussels", weight=180)
    return g


def make_triangle(repr: GraphRepr = GraphRepr.ADJACENCY_LIST) -> Graph[str]:
    """A—B—C—A triangle (has a cycle)."""
    g: Graph[str] = Graph(repr=repr)
    g.add_edge("A", "B")
    g.add_edge("B", "C")
    g.add_edge("C", "A")
    return g


def make_path(repr: GraphRepr = GraphRepr.ADJACENCY_LIST) -> Graph[str]:
    """A—B—C path (no cycle)."""
    g: Graph[str] = Graph(repr=repr)
    g.add_edge("A", "B")
    g.add_edge("B", "C")
    return g


def simple_path_oracle_cost(
    adjacency: dict[int, list[tuple[int, float]]], start: int, end: int
) -> float | None:
    """Find the minimum cost by enumerating all simple paths independently."""
    stack: list[tuple[int, frozenset[int], float]] = [(start, frozenset({start}), 0.0)]
    best: float | None = None
    while stack:
        node, visited, cost = stack.pop()
        if node == end:
            if best is None or cost < best:
                best = cost
            continue
        for neighbour, weight in adjacency[node]:
            if neighbour not in visited:
                stack.append((neighbour, visited | {neighbour}, cost + weight))
    return best


# ---------------------------------------------------------------------------
# TestConstruction
# ---------------------------------------------------------------------------


class TestConstruction:
    """Graph can be built with either representation."""

    def test_default_repr_is_adjacency_list(self) -> None:
        g: Graph[str] = Graph()
        assert g._repr is GraphRepr.ADJACENCY_LIST

    def test_adjacency_matrix_repr(self) -> None:
        g: Graph[str] = Graph(repr=GraphRepr.ADJACENCY_MATRIX)
        assert g._repr is GraphRepr.ADJACENCY_MATRIX

    @_parametrize("repr", list(GraphRepr))
    def test_empty_graph_has_zero_nodes(self, repr: GraphRepr) -> None:
        empty_graph: Graph[str] = Graph(repr=repr)
        assert len(empty_graph) == 0
        assert empty_graph.nodes() == frozenset()

    def test_repr_string(self) -> None:
        g: Graph[int] = Graph()
        g.add_node(1)
        assert "Graph(" in repr(g)
        assert "nodes=1" in repr(g)


# ---------------------------------------------------------------------------
# TestNodeOperations
# ---------------------------------------------------------------------------


class TestNodeOperations:
    """add_node, remove_node, has_node, nodes."""

    @_parametrize("repr", list(GraphRepr))
    def test_add_node(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_node("A")
        assert g.has_node("A")
        assert len(g) == 1

    @_parametrize("repr", list(GraphRepr))
    def test_add_node_idempotent(self, repr: GraphRepr) -> None:
        """Adding the same node twice is a no-op."""
        g: Graph[str] = Graph(repr=repr)
        g.add_node("A")
        g.add_node("A")
        assert len(g) == 1

    @_parametrize("repr", list(GraphRepr))
    def test_has_node_false(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        assert not g.has_node("X")

    @_parametrize("repr", list(GraphRepr))
    def test_nodes_returns_frozenset(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_node("A")
        g.add_node("B")
        assert g.nodes() == frozenset({"A", "B"})

    @_parametrize("repr", list(GraphRepr))
    def test_remove_node(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B")
        g.remove_node("A")
        assert not g.has_node("A")
        assert not g.has_edge("A", "B")
        assert not g.has_edge("B", "A")
        assert g.has_node("B")

    @_parametrize("repr", list(GraphRepr))
    def test_remove_node_missing_raises(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        with _raises(KeyError):
            g.remove_node("X")

    @_parametrize("repr", list(GraphRepr))
    def test_contains(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_node("A")
        assert "A" in g
        assert "B" not in g

    @_parametrize("repr", list(GraphRepr))
    def test_len(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        for c in "ABCDE":
            g.add_node(c)
        assert len(g) == 5


# ---------------------------------------------------------------------------
# TestEdgeOperations
# ---------------------------------------------------------------------------


class _EqualReprEdgeLabel:
    """Distinct hash keys can have the same display text."""

    def __init__(self, key: int) -> None:
        self.key = key

    def __hash__(self) -> int:
        return self.key

    def __eq__(self, other: object) -> bool:
        return isinstance(other, _EqualReprEdgeLabel) and self.key == other.key

    def __repr__(self) -> str:
        return "same-rendering"


def _observed_edge_state(
    graph: Graph[object], labels: Sequence[object]
) -> dict[tuple[int, int], dict[str, object]]:
    """Read public edge state by independent integer slots, including properties."""
    observed: dict[tuple[int, int], dict[str, object]] = {}
    for left in range(len(labels)):
        for right in range(left, len(labels)):
            u, v = labels[left], labels[right]
            assert graph.has_edge(u, v) == graph.has_edge(v, u)
            if graph.has_edge(u, v):
                properties = graph.edge_properties(u, v)
                assert properties == graph.edge_properties(v, u)
                observed[(left, right)] = dict(properties)
    return observed


def _edge_state_accepted(
    observed: dict[tuple[int, int], dict[str, object]],
    expected: dict[tuple[int, int], dict[str, object]],
) -> bool:
    """Apply one model predicate to live and deliberately fabricated states."""
    return observed == expected


class TestEdgeOperations:
    """add_edge, remove_edge, has_edge, edges, edge_weight."""

    @_parametrize("repr", list(GraphRepr))
    def test_add_edge_both_directions(self, repr: GraphRepr) -> None:
        """An undirected edge is accessible from both endpoints."""
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B", weight=2.5)
        assert g.has_edge("A", "B")
        assert g.has_edge("B", "A")

    @_parametrize("repr", list(GraphRepr))
    def test_add_edge_creates_nodes(self, repr: GraphRepr) -> None:
        """add_edge implicitly creates missing nodes."""
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B")
        assert g.has_node("A")
        assert g.has_node("B")

    @_parametrize("repr", list(GraphRepr))
    def test_default_weight_is_one(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B")
        assert g.edge_weight("A", "B") == 1.0

    @_parametrize("repr", list(GraphRepr))
    def test_update_edge_weight(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B", weight=3.0)
        g.add_edge("A", "B", weight=7.0)  # update
        assert g.edge_weight("A", "B") == 7.0

    @_parametrize("repr", list(GraphRepr))
    def test_remove_edge(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B")
        g.remove_edge("A", "B")
        assert not g.has_edge("A", "B")
        assert not g.has_edge("B", "A")
        # Nodes still exist.
        assert g.has_node("A")
        assert g.has_node("B")

    @_parametrize("repr", list(GraphRepr))
    def test_remove_missing_edge_raises(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_node("A")
        g.add_node("B")
        with _raises(KeyError):
            g.remove_edge("A", "B")

    @_parametrize("repr", list(GraphRepr))
    def test_remove_nan_self_loop_cleans_properties(self, repr: GraphRepr) -> None:
        nan = float("nan")
        graph: Graph[object] = Graph(repr=repr)
        graph.add_edge(nan, nan, weight=0.0, properties={"tag": "old"})
        graph.add_edge(None, "other", properties={"tag": "keep"})
        before_nodes = graph.nodes()

        graph.remove_edge(nan, nan)
        assert graph.nodes() == before_nodes
        assert not graph.has_edge(nan, nan)
        assert graph.edge_properties(None, "other") == {
            "tag": "keep",
            "weight": 1.0,
        }
        with _raises(KeyError):
            graph.edge_properties(nan, nan)

        graph.add_edge(nan, nan, weight=2.0)
        assert graph.edge_properties(nan, nan) == {"weight": 2.0}

    @_parametrize("repr", list(GraphRepr))
    def test_remove_missing_edge_preserves_observable_state(
        self, repr: GraphRepr
    ) -> None:
        nan = float("nan")
        labels: tuple[object, ...] = (None, nan, "other")
        graph: Graph[object] = Graph(repr=repr)
        graph.set_graph_property("purpose", "retained")
        graph.add_node(None, {"tag": "node"})
        graph.add_node(nan)
        graph.add_edge(None, "other", properties={"tag": "edge"})
        before = (
            graph.nodes(),
            graph.graph_properties(),
            graph.node_properties(None),
            _observed_edge_state(graph, labels),
        )
        with _raises(KeyError):
            graph.remove_edge(nan, None)
        assert (
            graph.nodes(),
            graph.graph_properties(),
            graph.node_properties(None),
            _observed_edge_state(graph, labels),
        ) == before

    @_parametrize("repr", list(GraphRepr))
    def test_remove_equal_key_and_distinct_nan_endpoints(self, repr: GraphRepr) -> None:
        graph: Graph[object] = Graph(repr=repr)
        first, equal_key = _EqualReprEdgeLabel(1), _EqualReprEdgeLabel(1)
        other = _EqualReprEdgeLabel(2)
        nan_left, nan_right = float("nan"), float("nan")
        graph.add_edge(first, first, properties={"tag": "self"})
        graph.add_edge(nan_left, nan_right, weight=0.0)
        graph.add_edge(None, other)

        graph.remove_edge(equal_key, first)
        assert not graph.has_edge(first, equal_key)
        assert graph.has_edge(nan_left, nan_right)
        graph.remove_edge(nan_right, nan_left)
        assert not graph.has_edge(nan_left, nan_right)
        assert graph.has_edge(None, other)
        assert len(graph.nodes()) == 5

    @_parametrize("repr", list(GraphRepr))
    def test_remove_edge_index_model_finite(self, repr: GraphRepr) -> None:
        """Enumerate all edge sets over four index-identified labels."""
        labels: tuple[object, ...] = (
            None,
            float("nan"),
            float("nan"),
            _EqualReprEdgeLabel(1),
        )
        pairs = [(i, j) for i in range(4) for j in range(i, 4)]
        for mask in range(1 << len(pairs)):
            graph: Graph[object] = Graph(repr=repr)
            for label in labels:
                graph.add_node(label)
            expected: dict[tuple[int, int], dict[str, object]] = {}
            for bit, pair in enumerate(pairs):
                if mask & (1 << bit):
                    left, right = pair
                    weight = 0.0 if left == right else 2.0
                    graph.add_edge(
                        labels[left],
                        labels[right],
                        weight=weight,
                        properties={"tag": f"old-{left}-{right}"},
                    )
                    expected[pair] = {
                        "tag": f"old-{left}-{right}",
                        "weight": weight,
                    }
            assert len(graph.nodes()) == len(labels)
            assert _edge_state_accepted(
                _observed_edge_state(graph, labels), expected
            ), mask

            for pair in tuple(expected):
                left, right = pair
                graph.remove_edge(labels[right], labels[left])
                del expected[pair]
                assert _edge_state_accepted(
                    _observed_edge_state(graph, labels), expected
                ), (mask, pair)
                graph.add_edge(labels[left], labels[right], weight=0.0)
                expected[pair] = {"weight": 0.0}
                assert _edge_state_accepted(
                    _observed_edge_state(graph, labels), expected
                ), (mask, pair, "re-add")

    @_parametrize("repr", list(GraphRepr))
    def test_remove_edge_replay_and_model_negatives(self, repr: GraphRepr) -> None:
        """Replay byte seeds with an index model, including stale properties."""
        from random import Random

        labels: tuple[object, ...] = (
            None,
            float("nan"),
            float("nan"),
            _EqualReprEdgeLabel(1),
            _EqualReprEdgeLabel(2),
            "tail",
        )
        for seed in range(128):
            seed_bytes = seed.to_bytes(2, "little")
            rng = Random(int.from_bytes(seed_bytes, "little"))
            graph: Graph[object] = Graph(repr=repr)
            for label in labels:
                graph.add_node(label)
            expected: dict[tuple[int, int], dict[str, object]] = {}
            for step in range(64):
                left, right = sorted(
                    (rng.randrange(len(labels)), rng.randrange(len(labels)))
                )
                pair = (left, right)
                u, v = labels[left], labels[right]
                if rng.randrange(3) == 0 and pair in expected:
                    graph.remove_edge(v, u)
                    del expected[pair]
                elif pair not in expected:
                    weight = 0.0 if step % 2 == 0 else 3.0
                    tag = f"{seed}-{step}"
                    graph.add_edge(u, v, weight=weight, properties={"tag": tag})
                    expected[pair] = {"tag": tag, "weight": weight}
                else:
                    missing = next(
                        (
                            (i, j)
                            for i in range(len(labels))
                            for j in range(i, len(labels))
                            if (i, j) not in expected
                        ),
                        None,
                    )
                    if missing is not None:
                        before = _observed_edge_state(graph, labels)
                        with _raises(KeyError):
                            graph.remove_edge(labels[missing[0]], labels[missing[1]])
                        assert _observed_edge_state(graph, labels) == before
                assert _edge_state_accepted(
                    _observed_edge_state(graph, labels), expected
                ), (seed_bytes.hex(), step)

        graph: Graph[object] = Graph(repr=repr)
        nan = float("nan")
        slots: tuple[object, ...] = (nan, "other")
        graph.add_edge(nan, nan, weight=0.0, properties={"tag": "old"})
        old = {(0, 0): {"tag": "old", "weight": 0.0}}
        observed = _observed_edge_state(graph, slots)
        assert _edge_state_accepted(observed, old)
        extra = dict(observed)
        extra[(0, 1)] = {"weight": 1.0}
        assert not _edge_state_accepted(extra, old)
        graph.remove_edge(nan, nan)
        assert _edge_state_accepted(_observed_edge_state(graph, slots), {})
        assert not _edge_state_accepted(old, {})  # stale edge
        graph.add_edge(nan, nan)
        fresh = {(0, 0): {"weight": 1.0}}
        assert _edge_state_accepted(_observed_edge_state(graph, slots), fresh)
        assert not _edge_state_accepted(old, fresh)  # stale property

    @_parametrize("repr", list(GraphRepr))
    def test_edges_no_duplicates(self, repr: GraphRepr) -> None:
        """Each undirected edge appears exactly once in edges()."""
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B", weight=1.0)
        g.add_edge("B", "C", weight=2.0)
        assert len(g.edges()) == 2

    @_parametrize("repr", list(GraphRepr))
    def test_edge_weight_missing_raises(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_node("A")
        g.add_node("B")
        with _raises(KeyError):
            g.edge_weight("A", "B")

    @_parametrize("repr", list(GraphRepr))
    def test_has_edge_false_unknown_node(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        assert not g.has_edge("X", "Y")


# ---------------------------------------------------------------------------
# TestPropertyBags
# ---------------------------------------------------------------------------


class TestPropertyBags:
    """Graph, node, and edge property bags."""

    @_parametrize("repr", list(GraphRepr))
    def test_graph_properties(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.set_graph_property("name", "city-map")
        g.set_graph_property("version", 1)
        assert g.graph_properties() == {"name": "city-map", "version": 1}

        g.remove_graph_property("version")
        assert g.graph_properties() == {"name": "city-map"}

    @_parametrize("repr", list(GraphRepr))
    def test_node_properties_merge_and_copy(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_node("A", {"kind": "input"})
        g.add_node("A", {"trainable": False})
        g.set_node_property("A", "slot", 0)
        assert g.node_properties("A") == {
            "kind": "input",
            "trainable": False,
            "slot": 0,
        }

        copy = g.node_properties("A")
        copy["kind"] = "mutated"
        assert g.node_properties("A")["kind"] == "input"

        g.remove_node_property("A", "slot")
        assert g.node_properties("A") == {
            "kind": "input",
            "trainable": False,
        }

    @_parametrize("repr", list(GraphRepr))
    def test_edge_properties_include_canonical_weight(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B", weight=2.5, properties={"role": "distance"})

        assert g.edge_properties("A", "B") == {
            "role": "distance",
            "weight": 2.5,
        }
        assert g.edge_properties("B", "A") == {
            "role": "distance",
            "weight": 2.5,
        }

        g.set_edge_property("B", "A", "weight", 7)
        assert g.edge_weight("A", "B") == 7.0
        assert g.edge_properties("A", "B")["weight"] == 7

        g.set_edge_property("A", "B", "trainable", True)
        g.remove_edge_property("A", "B", "role")
        assert g.edge_properties("A", "B") == {
            "trainable": True,
            "weight": 7.0,
        }

    @_parametrize("repr", list(GraphRepr))
    def test_removing_structure_removes_properties(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_node("A", {"kind": "input"})
        g.add_edge("A", "B", weight=3, properties={"role": "data"})

        g.remove_edge("A", "B")
        with _raises(KeyError):
            g.edge_properties("A", "B")

        g.add_edge("A", "B", weight=3, properties={"role": "data"})
        g.remove_node("A")
        with _raises(KeyError):
            g.node_properties("A")
        with _raises(KeyError):
            g.edge_properties("A", "B")

    @_parametrize("repr", list(GraphRepr))
    def test_weight_property_validation_and_reset(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B", weight=3)

        with _raises(ValueError, match="must be numeric"):
            g.set_edge_property("A", "B", "weight", True)

        g.remove_edge_property("B", "A", "weight")
        assert g.edge_weight("A", "B") == 1.0
        assert g.edge_properties("A", "B")["weight"] == 1.0


# ---------------------------------------------------------------------------
# TestNeighborhood
# ---------------------------------------------------------------------------


class TestNeighborhood:
    """neighbors, neighbors_weighted, degree."""

    @_parametrize("repr", list(GraphRepr))
    def test_neighbors(self, repr: GraphRepr) -> None:
        g = make_graph(repr)
        assert g.neighbors("Amsterdam") == frozenset({"London", "Berlin", "Brussels"})

    @_parametrize("repr", list(GraphRepr))
    def test_neighbors_weighted(self, repr: GraphRepr) -> None:
        g = make_graph(repr)
        nw = g.neighbors_weighted("Amsterdam")
        assert nw["London"] == 520.0
        assert nw["Brussels"] == 180.0

    @_parametrize("repr", list(GraphRepr))
    def test_degree(self, repr: GraphRepr) -> None:
        g = make_graph(repr)
        assert g.degree("Amsterdam") == 3
        assert g.degree("Brussels") == 1

    @_parametrize("repr", list(GraphRepr))
    def test_neighbors_unknown_raises(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        with _raises(KeyError):
            g.neighbors("X")

    @_parametrize("repr", list(GraphRepr))
    def test_isolated_node_has_degree_zero(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_node("A")
        assert g.degree("A") == 0
        assert g.neighbors("A") == frozenset()


# ---------------------------------------------------------------------------
# TestBFS
# ---------------------------------------------------------------------------


class TestBFS:
    @_parametrize("repr", list(GraphRepr))
    def test_bfs_connected(self, repr: GraphRepr) -> None:
        g = make_path(repr)
        result = bfs(g, "A")
        assert result[0] == "A"
        assert set(result) == {"A", "B", "C"}

    @_parametrize("repr", list(GraphRepr))
    def test_bfs_single_node(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_node("A")
        assert bfs(g, "A") == ["A"]

    @_parametrize("repr", list(GraphRepr))
    def test_bfs_disconnected_only_reachable(self, repr: GraphRepr) -> None:
        """BFS only visits nodes reachable from start."""
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B")
        g.add_node("C")  # isolated
        assert set(bfs(g, "A")) == {"A", "B"}

    @_parametrize("repr", list(GraphRepr))
    def test_bfs_level_order(self, repr: GraphRepr) -> None:
        """A star graph: centre visited before all leaves."""
        g: Graph[str] = Graph(repr=repr)
        for leaf in "BCDE":
            g.add_edge("A", leaf)
        result = bfs(g, "A")
        assert result[0] == "A"
        assert set(result[1:]) == set("BCDE")


# ---------------------------------------------------------------------------
# TestDFS
# ---------------------------------------------------------------------------


class TestDFS:
    @_parametrize("repr", list(GraphRepr))
    def test_dfs_visits_all_reachable(self, repr: GraphRepr) -> None:
        g = make_path(repr)
        assert set(dfs(g, "A")) == {"A", "B", "C"}

    @_parametrize("repr", list(GraphRepr))
    def test_dfs_single_node(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_node("X")
        assert dfs(g, "X") == ["X"]

    @_parametrize("repr", list(GraphRepr))
    def test_dfs_disconnected_only_reachable(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B")
        g.add_node("C")
        assert set(dfs(g, "A")) == {"A", "B"}

    @_parametrize("repr", list(GraphRepr))
    def test_dfs_start_is_first(self, repr: GraphRepr) -> None:
        g = make_path(repr)
        assert dfs(g, "A")[0] == "A"


# ---------------------------------------------------------------------------
# TestIsConnected
# ---------------------------------------------------------------------------


class TestIsConnected:
    @_parametrize("repr", list(GraphRepr))
    def test_connected(self, repr: GraphRepr) -> None:
        assert is_connected(make_graph(repr))

    @_parametrize("repr", list(GraphRepr))
    def test_disconnected(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B")
        g.add_node("C")
        assert not is_connected(g)

    @_parametrize("repr", list(GraphRepr))
    def test_empty_graph_is_connected(self, repr: GraphRepr) -> None:
        assert is_connected(Graph(repr=repr))

    @_parametrize("repr", list(GraphRepr))
    def test_single_node_is_connected(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_node("A")
        assert is_connected(g)


# ---------------------------------------------------------------------------
# TestConnectedComponents
# ---------------------------------------------------------------------------


class TestConnectedComponents:
    @_parametrize("repr", list(GraphRepr))
    def test_three_components(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B")
        g.add_edge("B", "C")
        g.add_edge("D", "E")
        g.add_node("F")
        comps = connected_components(g)
        assert len(comps) == 3
        assert frozenset({"A", "B", "C"}) in comps
        assert frozenset({"D", "E"}) in comps
        assert frozenset({"F"}) in comps

    @_parametrize("repr", list(GraphRepr))
    def test_connected_graph_one_component(self, repr: GraphRepr) -> None:
        comps = connected_components(make_graph(repr))
        assert len(comps) == 1

    @_parametrize("repr", list(GraphRepr))
    def test_empty_graph_no_components(self, repr: GraphRepr) -> None:
        assert connected_components(Graph(repr=repr)) == []


# ---------------------------------------------------------------------------
# TestHasCycle
# ---------------------------------------------------------------------------


class TestHasCycle:
    @_parametrize("repr", list(GraphRepr))
    def test_triangle_has_cycle(self, repr: GraphRepr) -> None:
        assert has_cycle(make_triangle(repr))

    @_parametrize("repr", list(GraphRepr))
    def test_path_no_cycle(self, repr: GraphRepr) -> None:
        assert not has_cycle(make_path(repr))

    @_parametrize("repr", list(GraphRepr))
    def test_empty_graph_no_cycle(self, repr: GraphRepr) -> None:
        assert not has_cycle(Graph(repr=repr))

    @_parametrize("repr", list(GraphRepr))
    def test_single_node_no_cycle(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_node("A")
        assert not has_cycle(g)

    @_parametrize("repr", list(GraphRepr))
    def test_disconnected_one_component_cyclic(self, repr: GraphRepr) -> None:
        """Cycle in one component; other is acyclic — overall has_cycle is True."""
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B")
        g.add_edge("B", "C")
        g.add_edge("C", "A")  # cycle
        g.add_edge("D", "E")  # path, no cycle
        assert has_cycle(g)

    @_parametrize("repr", list(GraphRepr))
    def test_star_no_cycle(self, repr: GraphRepr) -> None:
        """Star graph (centre + leaves) has no cycle."""
        g: Graph[str] = Graph(repr=repr)
        for leaf in "BCDE":
            g.add_edge("A", leaf)
        assert not has_cycle(g)


# ---------------------------------------------------------------------------
# TestShortestPath
# ---------------------------------------------------------------------------


class TestShortestPath:
    @_parametrize("repr", list(GraphRepr))
    def test_unweighted_path(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B")
        g.add_edge("B", "C")
        g.add_edge("C", "D")
        path = shortest_path(g, "A", "D")
        assert path == ["A", "B", "C", "D"]

    @_parametrize("repr", list(GraphRepr))
    def test_weighted_prefers_lower_weight(self, repr: GraphRepr) -> None:
        """Dijkstra picks the cheaper route even if it has more hops."""
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B", weight=1.0)
        g.add_edge("B", "D", weight=10.0)
        g.add_edge("A", "C", weight=3.0)
        g.add_edge("C", "D", weight=3.0)
        # A→B→D costs 11;  A→C→D costs 6.
        path = shortest_path(g, "A", "D")
        assert path == ["A", "C", "D"]

    @_parametrize("repr", list(GraphRepr))
    def test_same_start_end(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_node("A")
        assert shortest_path(g, "A", "A") == ["A"]

    @_parametrize("repr", list(GraphRepr))
    def test_no_path_returns_empty(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_node("A")
        g.add_node("B")
        assert shortest_path(g, "A", "B") == []

    @_parametrize("repr", list(GraphRepr))
    def test_weighted_city_graph(self, repr: GraphRepr) -> None:
        """The lower-weight London-to-Berlin route goes through Amsterdam."""
        g = make_graph(repr)
        path = shortest_path(g, "London", "Berlin")
        assert path == ["London", "Amsterdam", "Berlin"]

    @_parametrize("repr", list(GraphRepr))
    def test_direct_edge(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B", weight=5.0)
        assert shortest_path(g, "A", "B") == ["A", "B"]

    @_parametrize("repr", list(GraphRepr))
    def test_invalid_weights_are_rejected_before_shortcuts_and_search(
        self, repr: GraphRepr
    ) -> None:
        """Guard the negative-cycle regression in a bounded child process."""
        child = textwrap.dedent(
            """
            import math
            import sys
            from graph import Graph, GraphRepr, shortest_path

            graph_repr = GraphRepr[sys.argv[1]]

            def signature(graph):
                return tuple(sorted(
                    (repr(u), repr(v), repr(weight), repr(graph.edge_properties(u, v)))
                    for u, v, weight in graph.edges()
                ))

            def require_rejection(graph, start, end):
                before = signature(graph)
                try:
                    shortest_path(graph, start, end)
                except ValueError as error:
                    if "finite nonnegative" not in str(error):
                        raise
                else:
                    raise AssertionError("invalid edge weight was accepted")
                assert signature(graph) == before, "validation mutated the graph"

            bad_weights = (-1.0, math.nan, math.inf, -math.inf)
            for update in (False, True):
                for weight in bad_weights:
                    graph = Graph(repr=graph_repr)
                    graph.add_edge("A", "B", weight=1.0)
                    if update:
                        graph.add_edge("C", "D", weight=1.0)
                        graph.set_edge_property("C", "D", "weight", weight)
                    else:
                        graph.add_edge("C", "D", weight=weight)
                    # The bad edge is disconnected from A. Both a same-node
                    # query and a disconnected-target query must still reject.
                    require_rejection(graph, "A", "A")
                    require_rejection(graph, "A", "C")
                    require_rejection(graph, "missing", "also-missing")

                    loop_graph = Graph(repr=graph_repr)
                    loop_graph.add_node("A")
                    loop_graph.add_node("C")
                    if update:
                        loop_graph.add_edge("C", "C", weight=1.0)
                        loop_graph.set_edge_property("C", "C", "weight", weight)
                    else:
                        loop_graph.add_edge("C", "C", weight=weight)
                    # Matrix edges() omits diagonal entries; adjacency-based
                    # preflight must still find this disconnected self-loop.
                    require_rejection(loop_graph, "A", "A")

            # A reachable invalid self-loop is also bounded by the child
            # timeout: without preflight a negative loop repeatedly relaxes.
            for update in (False, True):
                loop_graph = Graph(repr=graph_repr)
                loop_graph.add_edge("A", "A", weight=1.0 if update else -1.0)
                if update:
                    loop_graph.set_edge_property("A", "A", "weight", -1.0)
                loop_graph.add_node("C")
                require_rejection(loop_graph, "A", "C")

            # This is the observed liveness hazard: a reachable negative
            # undirected edge creates a negative cycle, while C is disconnected.
            for update in (False, True):
                graph = Graph(repr=graph_repr)
                graph.add_edge("A", "B", weight=1.0 if update else -1.0)
                if update:
                    graph.set_edge_property("A", "B", "weight", -1.0)
                graph.add_node("C")
                require_rejection(graph, "A", "C")
            print("all invalid-weight cases rejected without mutation")
            """
        )
        env = os.environ.copy()
        src = str(Path(__file__).resolve().parents[1] / "src")
        env["PYTHONPATH"] = os.pathsep.join(
            part for part in (src, env.get("PYTHONPATH", "")) if part
        )
        try:
            result = subprocess.run(
                [sys.executable, "-c", child, repr.name],
                capture_output=True,
                check=False,
                env=env,
                text=True,
                timeout=5,
            )
        except subprocess.TimeoutExpired as exc:
            raise AssertionError(
                "shortest_path did not reject an invalid weight within five seconds"
            ) from exc
        assert result.returncode == 0, result.stdout + result.stderr
        assert "all invalid-weight cases rejected without mutation" in result.stdout

    @_parametrize("repr", list(GraphRepr))
    def test_huge_integer_weight_raises_value_error(self, repr: GraphRepr) -> None:
        """Both representations retain huge ints until shortest-path validation."""
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B", weight=10**400)
        with _raises(ValueError, match="finite nonnegative"):
            shortest_path(g, "A", "B")

    @_parametrize("repr", list(GraphRepr))
    def test_valid_missing_endpoint_behavior_is_preserved(
        self, repr: GraphRepr
    ) -> None:
        """Keep the existing BFS and weighted-search missing-node behavior."""
        unit: Graph[str] = Graph(repr=repr)
        unit.add_edge("A", "B", weight=1.0)
        with _raises(KeyError):
            shortest_path(unit, "missing", "B")
        assert shortest_path(unit, "A", "missing") == []

        weighted: Graph[str] = Graph(repr=repr)
        weighted.add_edge("A", "B", weight=2.0)
        with _raises(KeyError):
            shortest_path(weighted, "missing", "B")
        with _raises(KeyError):
            shortest_path(weighted, "A", "missing")

    def test_zero_weight_edge_remains_valid_in_adjacency_list(self) -> None:
        """The list representation can store a real zero-cost edge."""
        g: Graph[str] = Graph(repr=GraphRepr.ADJACENCY_LIST)
        g.add_edge("A", "B", weight=0.0)
        g.add_edge("B", "C", weight=2.0)
        g.add_edge("A", "C", weight=5.0)

        assert shortest_path(g, "A", "C") == ["A", "B", "C"]

    @_parametrize("repr", list(GraphRepr))
    def test_shortest_path_matches_bounded_simple_path_oracle(
        self, repr: GraphRepr
    ) -> None:
        """Enumerate every simple path in each four-node input graph."""
        nodes = (0, 1, 2, 3)
        possible_edges = tuple(itertools.combinations(nodes, 2))
        choices: tuple[float | None, ...] = (None, 1.0, 2.0)

        for weights in itertools.product(choices, repeat=len(possible_edges)):
            g: Graph[int] = Graph(repr=repr)
            for node in nodes:
                g.add_node(node)
            for (u, v), weight in zip(possible_edges, weights, strict=True):
                if weight is not None:
                    g.add_edge(u, v, weight=weight)

            adjacency: dict[int, list[tuple[int, float]]] = {node: [] for node in nodes}
            for u, v, weight in g.edges():
                adjacency[u].append((v, weight))
                adjacency[v].append((u, weight))

            expected_cost = simple_path_oracle_cost(adjacency, 0, 3)
            path = shortest_path(g, 0, 3)
            if expected_cost is None:
                assert path == []
                continue

            assert path[0] == 0 and path[-1] == 3
            actual_cost = sum(
                g.edge_weight(left, right)
                for left, right in zip(path, path[1:], strict=False)
            )
            assert actual_cost == expected_cost


# ---------------------------------------------------------------------------
# TestMinimumSpanningTree
# ---------------------------------------------------------------------------


class TestMinimumSpanningTree:
    @_parametrize("repr", list(GraphRepr))
    def test_mst_has_v_minus_one_edges(self, repr: GraphRepr) -> None:
        g = make_graph(repr)
        mst = minimum_spanning_tree(g)
        assert len(mst) == len(g) - 1

    @_parametrize("repr", list(GraphRepr))
    def test_mst_covers_all_nodes(self, repr: GraphRepr) -> None:
        g = make_graph(repr)
        mst = minimum_spanning_tree(g)
        nodes_in_mst: set[str] = set()
        for u, v, _ in mst:
            nodes_in_mst.add(u)
            nodes_in_mst.add(v)
        assert nodes_in_mst == set(g.nodes())

    @_parametrize("repr", list(GraphRepr))
    def test_mst_minimum_weight(self, repr: GraphRepr) -> None:
        """Triangle A—1—B—2—C—4—A: MST uses the two cheapest edges."""
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B", weight=1.0)
        g.add_edge("B", "C", weight=2.0)
        g.add_edge("C", "A", weight=4.0)
        mst = minimum_spanning_tree(g)
        total = sum(w for _, _, w in mst)
        assert total == _approx(3.0)

    @_parametrize("repr", list(GraphRepr))
    def test_mst_keeps_finite_negative_weight_support(self, repr: GraphRepr) -> None:
        """Kruskal can order finite negative weights without changing storage."""
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B", weight=-2.0)
        g.add_edge("B", "C", weight=3.0)
        g.add_edge("A", "C", weight=4.0)
        g.set_edge_property("A", "C", "weight", -4.0)

        mst = minimum_spanning_tree(g)
        assert sum(weight for _, _, weight in mst) == -6.0
        assert {weight for _, _, weight in mst} == {-4.0, -2.0}

    @_parametrize("repr", list(GraphRepr))
    def test_mst_empty_graph(self, repr: GraphRepr) -> None:
        assert minimum_spanning_tree(Graph(repr=repr)) == frozenset()

    @_parametrize("repr", list(GraphRepr))
    def test_mst_single_node(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_node("A")
        assert minimum_spanning_tree(g) == frozenset()

    @_parametrize("repr", list(GraphRepr))
    def test_mst_disconnected_raises(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "B")
        g.add_node("C")  # isolated
        with _raises(ValueError, match="not connected"):
            minimum_spanning_tree(g)


class TestMinimumSpanningForest:
    @_parametrize("repr", list(GraphRepr))
    def test_empty_isolated_loops_and_disconnected_components(
        self, repr: GraphRepr
    ) -> None:
        empty: MinimumSpanningForest[str] = minimum_spanning_forest(Graph(repr=repr))
        assert (empty.edges, empty.components, empty.total_weight) == ((), (), 0.0)
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("b", "a", weight=-2.0)
        g.add_edge("a", "a", weight=-100.0)
        g.add_edge("c", "d", weight=3.0)
        g.add_node("isolate")
        result = minimum_spanning_forest(g)
        assert result.edges == (("a", "b", -2.0), ("c", "d", 3.0))
        assert result.components == (
            frozenset({"a", "b"}),
            frozenset({"c", "d"}),
            frozenset({"isolate"}),
        )
        assert result.total_weight == 1.0
        with _raises(ValueError, match="not connected"):
            minimum_spanning_tree(g)

    @_parametrize("repr", list(GraphRepr))
    def test_equal_weight_ties_are_representation_independent(
        self, repr: GraphRepr
    ) -> None:
        g: Graph[str] = Graph(repr=repr)
        for edge in (("z", "x"), ("z", "y"), ("y", "x")):
            g.add_edge(*edge, weight=1.0)
        assert minimum_spanning_forest(g).edges == (("x", "y", 1.0), ("x", "z", 1.0))

    @_parametrize("repr", list(GraphRepr))
    def test_preflights_nonfinite_and_non_binary64_weights(
        self, repr: GraphRepr
    ) -> None:
        for bad in (math.nan, math.inf, -math.inf, 10**400):
            g: Graph[str] = Graph(repr=repr)
            g.add_edge("a", "b", weight=1.0)
            g.add_edge("x", "x", weight=bad)
            with _raises(ValueError, match="finite"):
                minimum_spanning_forest(g)
            with _raises(ValueError, match="finite"):
                minimum_spanning_tree(g)

    @_parametrize("repr", list(GraphRepr))
    def test_total_overflow_is_rejected(self, repr: GraphRepr) -> None:
        g: Graph[int] = Graph(repr=repr)
        g.add_edge(0, 1, weight=1.7e308)
        g.add_edge(2, 3, weight=1.7e308)
        with _raises(ValueError, match="total must be finite"):
            minimum_spanning_forest(g)

    @_parametrize("repr", list(GraphRepr))
    def test_largest_finite_weight_is_accepted(self, repr: GraphRepr) -> None:
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("a", "b", weight=sys.float_info.max)
        result = minimum_spanning_forest(g)
        assert result.total_weight == sys.float_info.max
        assert result.edges == (("a", "b", sys.float_info.max),)

    def test_result_constructor_validates_structure_and_total(self) -> None:
        with _raises(ValueError, match="equal"):
            MinimumSpanningForest(((1, 2, 1.0),), (frozenset({1, 2}),), 2.0)
        with _raises(ValueError, match="acyclic"):
            MinimumSpanningForest(
                ((1, 2, 1.0), (2, 3, 1.0), (1, 3, 1.0)),
                (frozenset({1, 2, 3}),),
                3.0,
            )
        with _raises(ValueError, match="finite"):
            MinimumSpanningForest(((1, 2, True),), (frozenset({1, 2}),), 1.0)
        with _raises(ValueError, match="finite"):
            MinimumSpanningForest((), (), True)

    @_parametrize("repr", list(GraphRepr))
    def test_k3_zero_weight_state_space_matches_mst_and_forest_oracle(
        self, repr: GraphRepr
    ) -> None:
        """Exhaust absent, zero, and tied positive K3 edges, including loops."""
        nodes = [0, 1, 2]
        pairs = list(itertools.combinations_with_replacement(nodes, 2))
        choices: tuple[float | None, ...] = (None, 0.0, 1.0)
        for weights in itertools.product(choices, repeat=len(pairs)):
            g: Graph[int] = Graph(repr=repr)
            expected_components: set[frozenset[int]] = set()
            for node in nodes:
                g.add_node(node)
            adjacency = {node: set() for node in nodes}
            for (left, right), weight in zip(pairs, weights, strict=True):
                if weight is not None:
                    g.add_edge(left, right, weight=weight)
                    adjacency[left].add(right)
                    adjacency[right].add(left)
            unseen = set(nodes)
            while unseen:
                seed = min(unseen)
                reached = {seed}
                pending = [seed]
                while pending:
                    current = pending.pop()
                    for neighbor in adjacency[current] - reached:
                        reached.add(neighbor)
                        pending.append(neighbor)
                expected_components.add(frozenset(reached))
                unseen -= reached
            edges = list(g.edges())
            expected = _subset_forest_cost(nodes, edges)
            result = minimum_spanning_forest(g)
            assert result.total_weight == expected
            assert len(result.edges) == len(nodes) - len(result.components)
            assert set(result.components) == expected_components

            # A connected K3 has a spanning tree with the same optimum as its
            # forest. Isolates and disconnected cases remain forest-only.
            if len(result.components) == 1:
                tree = minimum_spanning_tree(g)
                assert len(tree) == len(nodes) - 1
                assert math.fsum(weight for _, _, weight in tree) == expected

        # A heavier but valid K3 tree must fail the exact subset oracle.
        edges = [(0, 1, 0.0), (1, 2, 1.0), (0, 2, 2.0)]
        assert _subset_forest_cost(nodes, edges) == 1.0
        assert math.fsum((0.0, 2.0)) != _subset_forest_cost(nodes, edges)

    def test_seeded_mutations_match_independent_four_node_subset_oracle(self) -> None:
        test_seeded_mutations_match_independent_four_node_subset_oracle()

    def test_subset_oracle_rejects_valid_but_suboptimal_forest(self) -> None:
        test_subset_oracle_rejects_valid_but_suboptimal_forest()

    def test_result_constructor_copies_mutable_inputs(self) -> None:
        edge = [1, 2, 1.0]
        edge_list = [edge]
        component = {1, 2}
        component_list = [component]
        result: MinimumSpanningForest[int] = MinimumSpanningForest(
            cast(tuple[tuple[int, int, float], ...], edge_list),
            cast(tuple[frozenset[int], ...], component_list),
            1.0,
        )

        edge[2] = 99.0
        edge_list.clear()
        component.add(3)
        component_list.clear()

        assert result.edges == ((1, 2, 1.0),)
        assert result.components == (frozenset({1, 2}),)
        assert result.total_weight == 1.0


def _subset_forest_cost(nodes: list[int], edges: list[tuple[int, int, float]]) -> float:
    """Independent exhaustive oracle over every edge subset (bounded to K4)."""
    original_components: set[frozenset[int]] = set()
    unseen = set(nodes)
    while unseen:
        seed = min(unseen)
        reached = {seed}
        frontier = [seed]
        while frontier:
            current = frontier.pop()
            for left, right, _ in edges:
                other = right if left == current else left if right == current else None
                if other is not None and other not in reached:
                    reached.add(other)
                    frontier.append(other)
        original_components.add(frozenset(reached))
        unseen -= reached

    best: float | None = None
    for mask in range(1 << len(edges)):
        chosen = [edge for index, edge in enumerate(edges) if mask & (1 << index)]
        parts = [{node} for node in nodes]
        acyclic = True
        for left, right, _ in chosen:
            a = next(part for part in parts if left in part)
            b = next(part for part in parts if right in part)
            if a is b:
                acyclic = False
                break
            a.update(b)
            parts.remove(b)
        if acyclic and {frozenset(part) for part in parts} == original_components:
            cost = math.fsum(weight for _, _, weight in chosen)
            if best is None or cost < best:
                best = cost
    assert best is not None
    return best


def test_seeded_mutations_match_independent_four_node_subset_oracle() -> None:
    import random

    rng = random.Random(731_029)
    nodes = [0, 1, 2, 3]
    possible = [(left, right) for left in nodes for right in nodes if left < right]
    for _ in range(120):
        g: Graph[int] = Graph()
        for node in nodes:
            g.add_node(node)
        for left, right in possible:
            if rng.random() < 0.58:
                g.add_edge(left, right, weight=float(rng.randrange(-5, 8)))
        edges = list(g.edges())
        result = minimum_spanning_forest(g)
        assert result.total_weight == _subset_forest_cost(nodes, edges)
        assert len(result.edges) == len(nodes) - len(result.components)


def test_subset_oracle_rejects_valid_but_suboptimal_forest() -> None:
    nodes = [0, 1, 2]
    edges = [(0, 1, 1.0), (1, 2, 2.0), (0, 2, 5.0)]
    assert _subset_forest_cost(nodes, edges) == 3.0
    # This alternative is a valid spanning tree, but it is not minimum.
    mutant_total = 1.0 + 5.0
    assert mutant_total != _subset_forest_cost(nodes, edges)


# ---------------------------------------------------------------------------
# TestEdgeCases
# ---------------------------------------------------------------------------


class TestEdgeCases:
    @_parametrize("repr", list(GraphRepr))
    def test_integer_nodes(self, repr: GraphRepr) -> None:
        g: Graph[int] = Graph(repr=repr)
        g.add_edge(1, 2)
        g.add_edge(2, 3)
        assert g.has_edge(1, 2)
        assert shortest_path(g, 1, 3) == [1, 2, 3]

    @_parametrize("repr", list(GraphRepr))
    def test_tuple_nodes(self, repr: GraphRepr) -> None:
        g: Graph[tuple[int, int]] = Graph(repr=repr)
        g.add_edge((0, 0), (0, 1))
        g.add_edge((0, 1), (1, 1))
        assert is_connected(g)

    def test_large_sparse_graph(self) -> None:
        """1000-node path graph — algorithms must complete quickly.

        Uses adjacency list only: adjacency matrix at V=1000 allocates V²=1M
        cells and makes neighbour iteration O(V), which is unnecessarily slow
        for this correctness + performance check.
        """
        g: Graph[int] = Graph(repr=GraphRepr.ADJACENCY_LIST)
        for i in range(999):
            g.add_edge(i, i + 1)
        assert len(g) == 1000
        assert is_connected(g)
        assert not has_cycle(g)

    @_parametrize("repr", list(GraphRepr))
    def test_complete_graph_k4(self, repr: GraphRepr) -> None:
        """K4: 4 nodes, 6 edges — fully connected, has many cycles."""
        g: Graph[str] = Graph(repr=repr)
        nodes = ["A", "B", "C", "D"]
        for i, u in enumerate(nodes):
            for v in nodes[i + 1 :]:
                g.add_edge(u, v)
        assert len(g.edges()) == 6
        assert is_connected(g)
        assert has_cycle(g)
        mst = minimum_spanning_tree(g)
        assert len(mst) == 3

    @_parametrize("repr", list(GraphRepr))
    def test_self_loop_not_added_as_neighbour(self, repr: GraphRepr) -> None:
        """A self-loop adds both endpoints; the node is its own neighbour."""
        g: Graph[str] = Graph(repr=repr)
        g.add_edge("A", "A", weight=1.0)
        assert g.has_edge("A", "A")
        assert "A" in g.neighbors("A")

    def test_all_three_node_edge_states_match_with_loops_and_zero_weights(self) -> None:
        """Exhaust all 3^6 edge states, including loops and zero weights."""
        nodes = (0, 1, 2)
        pairs = tuple(itertools.combinations_with_replacement(nodes, 2))
        choices: tuple[float | None, ...] = (None, 0.0, 2.0)
        for weights in itertools.product(choices, repeat=len(pairs)):
            expected = frozenset(
                (u, v, weight)
                for (u, v), weight in zip(pairs, weights, strict=True)
                if weight is not None
            )
            graphs = [Graph[int](repr=kind) for kind in GraphRepr]
            for graph in graphs:
                for node in nodes:
                    graph.add_node(node)
            for (u, v), weight in zip(pairs, weights, strict=True):
                if weight is not None:
                    for graph in graphs:
                        graph.add_edge(u, v, weight=weight)
            for graph in graphs:
                assert graph.edges() == expected
                for (u, v), weight in zip(pairs, weights, strict=True):
                    assert graph.has_edge(u, v) is (weight is not None)
                    if weight is None:
                        with _raises(KeyError):
                            graph.edge_weight(u, v)
                    else:
                        assert graph.edge_weight(u, v) == weight
                        assert graph.neighbors_weighted(u)[v] == weight

    def test_same_repr_nodes_keep_canonical_edge_and_property_identity(self) -> None:
        """Equal repr strings use insertion order and preserve unordered identity."""

        class SameReprNode:
            def __repr__(self) -> str:
                return "same"

        first, second = SameReprNode(), SameReprNode()
        for kind in GraphRepr:
            graph: Graph[SameReprNode] = Graph(repr=kind)
            graph.add_node(first)
            graph.add_node(second)
            graph.add_edge(first, second, weight=0.0, properties={"marker": "kept"})
            assert graph.edges() == frozenset({(first, second, 0.0)})
            assert graph.edge_properties(second, first)["marker"] == "kept"
            graph.add_edge(second, first, weight=2.0)
            assert graph.edges() == frozenset({(first, second, 2.0)})
            assert graph.edge_properties(first, second)["marker"] == "kept"
            graph.remove_edge(second, first)
            assert graph.edges() == frozenset()

    def test_zero_weight_node_removal_clears_parallel_matrix_slots(self) -> None:
        """Removing and re-adding a node cannot revive stale matrix edges."""
        for kind in GraphRepr:
            graph: Graph[int] = Graph(repr=kind)
            graph.add_edge(0, 1, weight=0.0)
            graph.add_edge(1, 2, weight=2.0)
            graph.remove_node(1)
            graph.add_node(1)
            assert graph.edges() == frozenset()
            assert not graph.has_edge(0, 1)
            assert not graph.has_edge(1, 2)
            graph.add_edge(0, 1, weight=0.0)
            assert graph.edges() == frozenset({(0, 1, 0.0)})

    def test_zero_weight_byte_action_history_matches_independent_model(self) -> None:
        """Replay a fixed 2048-action stream against a simple edge-map oracle."""
        nodes = tuple(range(3))
        graphs = [Graph[int](repr=kind) for kind in GraphRepr]
        for graph in graphs:
            for node in nodes:
                graph.add_node(node)
        expected: dict[tuple[int, int], float] = {}
        actions_path = (
            Path(__file__).resolve().parents[4]
            / "specs"
            / "DS-GRAPH-PY-ZERO-WEIGHT-ACTIONS.bin"
        )
        actions = actions_path.read_bytes()
        assert len(actions) == 4 * 2048
        for offset in range(0, len(actions), 4):
            u, v = sorted((actions[offset] % 3, actions[offset + 1] % 3))
            operation, raw_weight = actions[offset + 2] % 3, actions[offset + 3] % 3
            if operation == 0:
                weight = float(raw_weight)
                expected[(u, v)] = weight
                for graph in graphs:
                    graph.add_edge(u, v, weight=weight)
            elif operation == 1:
                if (u, v) in expected:
                    del expected[(u, v)]
                    for graph in graphs:
                        graph.remove_edge(u, v)
                else:
                    for graph in graphs:
                        with _raises(KeyError):
                            graph.remove_edge(u, v)
            elif (u, v) in expected:
                expected[(u, v)] = float(raw_weight)
                for graph in graphs:
                    graph.set_edge_property(u, v, "weight", float(raw_weight))
            else:
                for graph in graphs:
                    with _raises(KeyError):
                        graph.set_edge_property(u, v, "weight", float(raw_weight))
            expected_edges = frozenset((a, b, w) for (a, b), w in expected.items())
            for graph in graphs:
                assert graph.edges() == expected_edges
                for (a, b), weight in expected.items():
                    assert graph.has_edge(a, b)
                    assert graph.edge_weight(a, b) == weight


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test method to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all graph tests into a deterministic Suite."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if name.startswith("Test") and isinstance(obj, type):
            for method_name, member in obj.__dict__.items():
                if not (method_name.startswith("test_") and callable(member)):
                    continue
                param_spec: tuple[str, list[GraphRepr]] | None = getattr(
                    member, "_param_cases", None
                )
                if param_spec is None:

                    def _call(cls: type[Any] = obj, m: str = method_name) -> None:
                        getattr(cls(), m)()

                    suite.add(f"{obj.__name__}.{method_name}", _wrap(_call))
                else:
                    argname, values = param_spec
                    for value in values:

                        def _call_param(
                            cls: type[Any] = obj,
                            m: str = method_name,
                            key: str = argname,
                            val: GraphRepr = value,
                        ) -> None:
                            getattr(cls(), m)(**{key: val})

                        suite.add(
                            f"{obj.__name__}.{method_name}.{value.name}",
                            _wrap(_call_param),
                        )
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
