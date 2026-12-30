"""Independent finite two-color assignment checks for bipartite queries."""

from __future__ import annotations

import os
import unittest

from graph import Graph, GraphRepr, is_bipartite

LABELS = (0, 1, 2, 3, 4)
PAIRS = tuple((u, v) for u in LABELS for v in LABELS if u < v)
MASK64 = (1 << 64) - 1


class Model:
    """Own edge membership without reading Graph or using its traversal."""

    def __init__(self) -> None:
        self.nodes: set[int] = set()
        self.edges: set[frozenset[int]] = set()

    def add_edge(self, u: int, v: int) -> None:
        self.nodes.update((u, v))
        self.edges.add(frozenset((u, v)))

    def remove_edge(self, u: int, v: int) -> None:
        self.edges.discard(frozenset((u, v)))

    def remove_node(self, u: int) -> None:
        self.nodes.discard(u)
        self.edges = {edge for edge in self.edges if u not in edge}

    def expected(self) -> bool:
        # Brute-force every color assignment; a self-loop rejects them all.
        return any(
            all(len({(bits >> u) & 1 for u in edge}) == 2 for edge in self.edges)
            for bits in range(1 << len(LABELS))
        )


def accepts(model: Model, observed: bool) -> bool:
    return observed is model.expected()


def next_state(state: int) -> int:
    return (state * 6364136223846793005 + 1442695040888963407) & MASK64


def apply_action(model: Model, graph: Graph[int], action: int) -> None:
    u, v = (action >> 8) % 5, (action >> 16) % 5
    match action % 4:
        case 0:
            model.nodes.add(u)
            graph.add_node(u)
        case 1:
            model.add_edge(u, v)
            graph.add_edge(u, v, 0.0)
        case 2:
            model.remove_edge(u, v)
            if graph.has_edge(u, v):
                graph.remove_edge(u, v)
        case _:
            model.remove_node(u)
            if graph.has_node(u):
                graph.remove_node(u)


class SameRepr:
    def __init__(self, key: str) -> None:
        self.key = key

    def __hash__(self) -> int:
        return hash(self.key)

    def __eq__(self, other: object) -> bool:
        return isinstance(other, SameRepr) and self.key == other.key

    def __repr__(self) -> str:
        return "same"


class TestBipartite(unittest.TestCase):
    def test_finite_five_node_color_assignment_oracle(self) -> None:
        for repr_ in GraphRepr:
            for reverse in (False, True):
                for mask in range(1 << len(PAIRS)):
                    model = Model()
                    model.nodes.update(LABELS)
                    graph: Graph[int] = Graph(repr_)
                    for node in reversed(LABELS) if reverse else LABELS:
                        graph.add_node(node)
                    for bit, (u, v) in enumerate(PAIRS):
                        if mask & (1 << bit):
                            model.add_edge(u, v)
                            graph.add_edge(u, v, 0.0)
                    before = graph.nodes(), graph.edges()
                    self.assertTrue(
                        accepts(model, is_bipartite(graph)), (repr_, reverse, mask)
                    )
                    self.assertEqual(before, (graph.nodes(), graph.edges()))

    def test_direct_zero_loop_disconnected_and_remove_readd(self) -> None:
        for repr_ in GraphRepr:
            graph: Graph[object] = Graph(repr_)
            self.assertTrue(is_bipartite(graph))
            graph.add_node(None)
            graph.add_node("isolate")
            a, b = SameRepr("a"), SameRepr("b")
            self.assertEqual(repr(a), repr(b))
            self.assertNotEqual(a, b)
            graph.add_edge(a, b, 0.0)
            self.assertTrue(is_bipartite(graph))
            graph.add_edge(b, "c", 0.0)
            graph.add_edge("c", a, 0.0)
            self.assertFalse(is_bipartite(graph))
            graph.remove_edge("c", a)
            self.assertTrue(is_bipartite(graph))
            graph.add_edge("c", a, 0.0)
            self.assertFalse(is_bipartite(graph))
            graph.remove_node(b)
            self.assertTrue(is_bipartite(graph))
            graph.add_edge(None, None, 0.0)
            self.assertFalse(is_bipartite(graph))

    def test_seeded_mutation_histories(self) -> None:
        for repr_ in GraphRepr:
            for seed in range(128):
                state = seed ^ 0x9E3779B97F4A7C15
                model = Model()
                graph: Graph[int] = Graph(repr_)
                for step in range(24):
                    state = next_state(state)
                    apply_action(model, graph, state)
                    self.assertTrue(
                        accepts(model, is_bipartite(graph)),
                        (repr_, seed, step, model.edges),
                    )

    def test_byte_seed_corpus_with_replay_filter(self) -> None:
        selected = os.environ.get("GRAPH_BIPARTITE_FUZZ_SEED")
        seed_filter = int(selected) if selected is not None else None
        if seed_filter is not None and not 0 <= seed_filter < 256:
            raise ValueError("GRAPH_BIPARTITE_FUZZ_SEED must be 0..255")
        for repr_ in GraphRepr:
            for seed in range(256):
                if seed_filter is not None and seed != seed_filter:
                    continue
                state = seed ^ 0xD1B54A32D192ED03
                model = Model()
                graph: Graph[int] = Graph(repr_)
                for step in range(16):
                    state = next_state(state)
                    byte = state & 0xFF
                    action = byte | (((byte >> 2) % 5) << 8) | (((byte >> 5) % 5) << 16)
                    apply_action(model, graph, action)
                    self.assertTrue(
                        accepts(model, is_bipartite(graph)),
                        (repr_, seed, step, byte, model.edges),
                    )

    def test_fabricated_skipped_stale_and_extra_fail_same_predicate(self) -> None:
        model = Model()
        model.add_edge(0, 1)
        model.add_edge(1, 2)
        self.assertTrue(model.expected())
        model.add_edge(2, 0)  # completed mutation closes an odd cycle
        self.assertFalse(model.expected())
        self.assertFalse(accepts(model, True))
        self.assertTrue(accepts(model, False))
        model.remove_edge(2, 0)
        self.assertFalse(accepts(model, False))

    def test_twelve_thousand_node_list_path(self) -> None:
        graph: Graph[int] = Graph(GraphRepr.ADJACENCY_LIST)
        for node in range(11_999):
            graph.add_edge(node, node + 1, 0.0)
        self.assertTrue(is_bipartite(graph))
        graph.add_edge(0, 2, 0.0)
        self.assertFalse(is_bipartite(graph))


if __name__ == "__main__":
    unittest.main()
