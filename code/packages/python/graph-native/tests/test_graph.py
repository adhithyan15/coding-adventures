from __future__ import annotations

from coding_adventures_test_bootstrap import (
    Suite,
    approx,
    parametrize,
    raises,
    register_namespace,
    run_main,
)

from graph_native import (
    EdgeNotFoundError,
    Graph,
    GraphRepr,
    NodeNotFoundError,
    bfs,
    connected_components,
    dfs,
    has_cycle,
    is_connected,
    minimum_spanning_tree,
    shortest_path,
)


def make_graph(repr: GraphRepr) -> Graph:
    graph = Graph(repr=repr)
    graph.add_edge("London", "Paris", 300.0)
    graph.add_edge("London", "Amsterdam", 520.0)
    graph.add_edge("Paris", "Berlin", 878.0)
    graph.add_edge("Amsterdam", "Berlin", 655.0)
    graph.add_edge("Amsterdam", "Brussels", 180.0)
    return graph


# The checks below that take a ``repr_kind`` argument used to run once per graph
# representation through a parametrised fixture.  They are now plain ``check_*``
# functions, and ``register_tests`` registers each one once per representation
# (``test_x/ADJACENCY_LIST`` and ``test_x/ADJACENCY_MATRIX``).
REPR_KINDS = {
    "ADJACENCY_LIST": GraphRepr.ADJACENCY_LIST,
    "ADJACENCY_MATRIX": GraphRepr.ADJACENCY_MATRIX,
}


def check_node_and_edge_operations(repr_kind: GraphRepr) -> None:
    graph = Graph(repr=repr_kind)
    graph.add_node("A")
    graph.add_edge("A", "B", 2.5)

    assert graph.has_node("A")
    assert graph.has_node("B")
    assert graph.has_edge("A", "B")
    assert graph.has_edge("B", "A")
    assert graph.edge_weight("A", "B") == approx(2.5)
    assert graph.nodes() == frozenset({"A", "B"})
    assert graph.edges() == frozenset({("A", "B", 2.5)})
    assert graph.degree("A") == 1


def check_remove_edge_and_node_errors(repr_kind: GraphRepr) -> None:
    graph = Graph(repr=repr_kind)
    graph.add_edge("A", "B")
    graph.remove_edge("A", "B")
    graph.remove_node("B")

    with raises(EdgeNotFoundError):
        graph.remove_edge("A", "B")
    with raises(NodeNotFoundError):
        graph.neighbors("B")


def check_neighbors_weighted_and_repr(repr_kind: GraphRepr) -> None:
    graph = make_graph(repr_kind)
    assert graph.neighbors("Amsterdam") == frozenset({"London", "Berlin", "Brussels"})
    assert graph.neighbors_weighted("Amsterdam") == {
        "Berlin": 655.0,
        "Brussels": 180.0,
        "London": 520.0,
    }
    assert "Graph(" in repr(graph)


def check_traversals_and_connectivity(repr_kind: GraphRepr) -> None:
    graph = make_graph(repr_kind)
    assert bfs(graph, "London") == [
        "London",
        "Amsterdam",
        "Paris",
        "Berlin",
        "Brussels",
    ]
    assert dfs(graph, "London")[0] == "London"
    assert is_connected(graph)


def check_components_cycle_shortest_path_and_mst(repr_kind: GraphRepr) -> None:
    graph = make_graph(repr_kind)
    other = Graph(repr=repr_kind)
    other.add_edge("A", "B")
    other.add_edge("B", "C")
    other.add_edge("C", "A")
    other.add_edge("D", "E")

    components = connected_components(other)
    assert frozenset({"A", "B", "C"}) in components
    assert frozenset({"D", "E"}) in components
    assert has_cycle(other)

    assert shortest_path(graph, "London", "Berlin") == [
        "London",
        "Amsterdam",
        "Berlin",
    ]

    mst = minimum_spanning_tree(graph)
    assert len(mst) == len(graph) - 1
    assert sum(weight for _, _, weight in mst) == approx(1655.0)


def check_disconnected_mst_raises(repr_kind: GraphRepr) -> None:
    graph = Graph(repr=repr_kind)
    graph.add_edge("A", "B")
    graph.add_node("C")

    with raises(ValueError, match="not connected"):
        minimum_spanning_tree(graph)


def test_instance_algorithm_methods_and_dunders() -> None:
    graph = Graph()
    graph.add_edge("A", "B")
    graph.add_edge("B", "C")

    assert len(graph) == 3
    assert "A" in graph
    assert 7 not in graph
    assert graph.bfs("A") == ["A", "B", "C"]
    assert graph.dfs("A") == ["A", "B", "C"]
    assert graph.is_connected()
    assert graph.connected_components() == [frozenset({"A", "B", "C"})]
    assert not graph.has_cycle()
    assert graph.shortest_path("A", "C") == ["A", "B", "C"]
    assert graph.minimum_spanning_tree() == frozenset(
        {("A", "B", 1.0), ("B", "C", 1.0)}
    )


def register_tests(suite: Suite) -> None:
    """Register every test in this module into ``suite``.

    The ``check_*`` functions take a graph representation, so each is
    registered once per representation.
    """
    register_namespace(suite, "graph-native", globals())
    for name, check in list(globals().items()):
        if name.startswith("check_") and callable(check):
            parametrize(
                suite,
                f"graph-native/test_{name.removeprefix('check_')}",
                list(REPR_KINDS.values()),
                check,
                ids=list(REPR_KINDS),
            )


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
