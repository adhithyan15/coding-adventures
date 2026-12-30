"""Independent cut-vertex checks for the ordinary Python Graph."""

from __future__ import annotations

import os
import random
import unittest
from itertools import combinations

from graph import Graph, GraphRepr, articulation_points


def _edge(u: int, v: int) -> frozenset[int]:
    return frozenset((u, v))


class _Model:
    """Test-owned nodes and unordered edges; no production traversal calls."""

    def __init__(self) -> None:
        self.nodes: set[int] = set()
        self.edges: set[frozenset[int]] = set()

    def components(self, without: int | None = None) -> int:
        remaining = self.nodes - ({without} if without is not None else set())
        adjacency: dict[int, set[int]] = {node: set() for node in remaining}
        for endpoints in self.edges:
            pair = tuple(endpoints)
            if len(pair) == 2 and pair[0] in remaining and pair[1] in remaining:
                adjacency[pair[0]].add(pair[1])
                adjacency[pair[1]].add(pair[0])
        unseen = set(remaining)
        count = 0
        while unseen:
            count += 1
            start = unseen.pop()
            stack = [start]
            while stack:
                for neighbor in adjacency[stack.pop()] & unseen:
                    unseen.remove(neighbor)
                    stack.append(neighbor)
        return count

    def cuts(self) -> frozenset[int]:
        baseline = self.components()
        return frozenset(
            node for node in self.nodes if self.components(without=node) > baseline
        )


def _accepts(model: _Model, candidate: frozenset[int]) -> bool:
    return candidate == model.cuts()


def _apply_byte(graph: Graph[int], model: _Model, raw: int) -> None:
    op = raw % 5
    u = (raw >> 3) % 5
    v = (raw >> 6) % 5
    endpoints = _edge(u, v)
    if op == 0:
        graph.add_node(u)
        model.nodes.add(u)
    elif op in (1, 4):
        graph.add_edge(u, v, weight=0.0 if op == 4 else 2.0)
        model.nodes.update((u, v))
        model.edges.add(endpoints)
    elif op == 2 and u in model.nodes:
        graph.remove_node(u)
        model.nodes.remove(u)
        model.edges = {edge for edge in model.edges if u not in edge}
    elif op == 3 and endpoints in model.edges:
        graph.remove_edge(u, v)
        model.edges.remove(endpoints)


class _EqualRepr:
    def __repr__(self) -> str:
        return "same-label"


class TestArticulation(unittest.TestCase):
    def test_direct_labels_and_mutation(self) -> None:
        for representation in GraphRepr:
            with self.subTest(representation=representation):
                graph: Graph[object] = Graph(repr=representation)
                first, second = _EqualRepr(), _EqualRepr()
                graph.add_edge(None, first, 0.0)
                graph.add_edge(first, second, 2.0)
                graph.add_node("isolate")
                self.assertEqual(articulation_points(graph), frozenset((first,)))
                self.assertIsInstance(articulation_points(graph), frozenset)
                before_nodes, before_edges = graph.nodes(), graph.edges()
                self.assertEqual(articulation_points(graph), frozenset((first,)))
                self.assertEqual(graph.nodes(), before_nodes)
                self.assertEqual(graph.edges(), before_edges)
                graph.add_edge(None, second)
                graph.add_edge(None, None)
                self.assertEqual(articulation_points(graph), frozenset())
                graph.remove_edge(None, second)
                self.assertEqual(articulation_points(graph), frozenset((first,)))
                graph.remove_node(first)
                self.assertEqual(articulation_points(graph), frozenset())
                graph.add_edge(None, first)
                graph.add_edge(first, second)
                self.assertEqual(articulation_points(graph), frozenset((first,)))
                self.assertNotEqual(first, second)
                self.assertEqual(repr(first), repr(second))

    def test_empty_root_and_nonroot_cases(self) -> None:
        for representation in GraphRepr:
            graph: Graph[int] = Graph(repr=representation)
            self.assertEqual(articulation_points(graph), frozenset())
            graph.add_node(0)
            self.assertEqual(articulation_points(graph), frozenset())
            graph.add_edge(0, 1, 0.0)
            self.assertEqual(articulation_points(graph), frozenset())
            graph.add_edge(0, 2)
            self.assertEqual(articulation_points(graph), frozenset((0,)))
            graph.add_edge(1, 2)
            self.assertEqual(articulation_points(graph), frozenset())
            graph.add_edge(2, 3)
            self.assertEqual(articulation_points(graph), frozenset((2,)))
            graph.add_edge(3, 3)
            self.assertEqual(articulation_points(graph), frozenset((2,)))

    def test_finite_vertex_deletion_oracle(self) -> None:
        pairs = list(combinations(range(5), 2))
        for representation in GraphRepr:
            for order in (tuple(range(5)), tuple(reversed(range(5)))):
                for mask in range(1 << len(pairs)):
                    graph: Graph[int] = Graph(repr=representation)
                    model = _Model()
                    for node in order:
                        graph.add_node(node)
                        model.nodes.add(node)
                    for bit, (u, v) in enumerate(pairs):
                        if mask & (1 << bit):
                            graph.add_edge(u, v, 0.0 if bit % 2 == 0 else 2.0)
                            model.edges.add(_edge(u, v))
                    before_nodes, before_edges = graph.nodes(), graph.edges()
                    actual = articulation_points(graph)
                    self.assertTrue(
                        _accepts(model, actual),
                        f"repr={representation} order={order} mask={mask} "
                        f"expected={model.cuts()} actual={actual}",
                    )
                    self.assertEqual(graph.nodes(), before_nodes)
                    self.assertEqual(graph.edges(), before_edges)

    def test_persistent_seeded_histories(self) -> None:
        for representation in GraphRepr:
            for seed in range(128):
                graph: Graph[int] = Graph(repr=representation)
                model = _Model()
                rng = random.Random(seed)
                for step in range(24):
                    _apply_byte(graph, model, rng.randrange(256))
                    actual = articulation_points(graph)
                    self.assertTrue(
                        _accepts(model, actual),
                        f"repr={representation} seed={seed} step={step} "
                        f"expected={model.cuts()} actual={actual}",
                    )

    def test_replayable_byte_corpus(self) -> None:
        replay = os.getenv("PY_ARTICULATION_SEED")
        seeds = range(256) if replay is None else (int(replay),)
        for seed in seeds:
            if not 0 <= seed < 256:
                raise ValueError("PY_ARTICULATION_SEED must be 0..255")
            actions = random.Random(seed ^ 0xA7).randbytes(16)
            for representation in GraphRepr:
                graph: Graph[int] = Graph(repr=representation)
                model = _Model()
                for step, raw in enumerate(actions):
                    _apply_byte(graph, model, raw)
                    actual = articulation_points(graph)
                    self.assertTrue(
                        _accepts(model, actual),
                        f"repr={representation} seed={seed} step={step} "
                        f"raw={raw} expected={model.cuts()} actual={actual}",
                    )

    def test_same_predicate_rejects_skipped_and_stale(self) -> None:
        model = _Model()
        model.nodes.update((0, 1, 2))
        model.edges.update((_edge(0, 1), _edge(1, 2)))
        self.assertTrue(_accepts(model, frozenset((1,))))
        self.assertFalse(_accepts(model, frozenset()))
        self.assertFalse(_accepts(model, frozenset((0, 1))))
        model.edges.add(_edge(0, 2))
        self.assertFalse(_accepts(model, frozenset((1,))))
        self.assertTrue(_accepts(model, frozenset()))

    def test_deep_list_path(self) -> None:
        graph: Graph[int] = Graph()
        for node in range(12_000):
            graph.add_edge(node, node + 1)
        self.assertEqual(articulation_points(graph), frozenset(range(1, 12_000)))


if __name__ == "__main__":
    unittest.main()
