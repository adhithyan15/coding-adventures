"""Ownership, representation, and serialization tests for ConcurrentGraph."""

from __future__ import annotations

import copy
import itertools
import threading
from collections.abc import Callable
from typing import cast

import pytest
from coding_adventures_test_bootstrap import FuzzOptions, fuzz_function

from graph import ConcurrentGraph, Graph, GraphRepr, PropertyValue, shortest_path

REPRS = (GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX)


def test_constructor_and_invalid_weight_validation() -> None:
    with pytest.raises(TypeError, match="GraphRepr"):
        ConcurrentGraph("adjacency_list")  # type: ignore[arg-type]
    owner = ConcurrentGraph()
    for weight in (True, "1", object()):
        with pytest.raises(ValueError, match="numeric"):
            owner.add_edge("a", "b", weight)  # type: ignore[arg-type]
    assert owner.nodes() == frozenset()
    owner.add_edge("a", "b", float("inf"))
    with pytest.raises(ValueError, match="finite"):
        shortest_path(owner.snapshot(), "a", "missing")


@pytest.mark.parametrize("repr", REPRS)
def test_property_and_remove_api_compatibility(repr: GraphRepr) -> None:
    owner = ConcurrentGraph(repr)
    assert owner.repr is repr
    assert owner.graph_properties() == {}
    owner.set_graph_property("purpose", "test")
    assert owner.graph_properties() == {"purpose": "test"}
    owner.remove_graph_property("purpose")
    owner.add_edge("a", "b", 2, {"label": "initial"})
    owner.set_edge_property("a", "b", "label", "changed")
    owner.set_edge_property("a", "b", "weight", 3)
    assert owner.edge_weight("a", "b") == 3.0
    assert owner.edge_properties("b", "a") == {"label": "changed", "weight": 3.0}
    owner.remove_edge_property("b", "a", "label")
    owner.remove_edge_property("b", "a", "weight")
    assert owner.edge_weight("a", "b") == 1.0
    owner.remove_node("a")
    assert not owner.has_node("a")
    assert not owner.has_edge("a", "b")
    with pytest.raises(KeyError):
        owner.node_properties("a")
    with pytest.raises(KeyError):
        owner.edge_properties("a", "b")
    with pytest.raises(KeyError):
        owner.edge_weight("a", "b")
    with pytest.raises(KeyError):
        owner.remove_edge("a", "b")
    with pytest.raises(ValueError, match="numeric"):
        owner.set_edge_property("a", "b", "weight", "bad")
    owner.add_node("c", {"temporary": True})
    owner.remove_node_property("c", "temporary")
    assert owner.node_properties("c") == {}
    owner.set_graph_property("bad-value", True)
    with pytest.raises(TypeError):
        owner.set_graph_property("bad-value", [])  # type: ignore[arg-type]
    with pytest.raises(TypeError):
        owner.set_graph_property(StrSubclass("key"), "x")


@pytest.mark.parametrize("repr", REPRS)
def test_concurrent_reader_waits_for_owner_lock(repr: GraphRepr) -> None:
    owner = ConcurrentGraph(repr)
    started = threading.Event()
    finished = threading.Event()
    observed: list[Graph[str]] = []

    def reader() -> None:
        started.set()
        observed.append(owner.snapshot())
        finished.set()

    with owner._lock:
        thread = threading.Thread(target=reader)
        thread.start()
        assert started.wait(2)
        assert not finished.is_set()
    thread.join(2)
    assert not thread.is_alive()
    assert finished.is_set()
    assert observed[0].nodes() == frozenset()


@pytest.mark.parametrize("repr", REPRS)
def test_core_operations_match_sequential_graph(repr: GraphRepr) -> None:
    owner = ConcurrentGraph(repr)
    reference: Graph[str] = Graph(repr)
    owner.add_edge("a", "b", -2, {"kind": "rail"})
    reference.add_edge("a", "b", -2, {"kind": "rail"})
    owner.set_node_property("a", "rank", 3)
    reference.set_node_property("a", "rank", 3)
    assert owner.nodes() == reference.nodes()
    assert owner.edges() == reference.edges()
    assert owner.edge_properties("b", "a") == reference.edge_properties("b", "a")
    assert owner.node_properties("a") == reference.node_properties("a")
    assert owner.snapshot().edges() == reference.edges()
    with pytest.raises(ValueError, match="nonnegative"):
        shortest_path(owner.snapshot(), "a", "b")


def test_copy_alias_and_deepcopy_policy() -> None:
    owner = ConcurrentGraph()
    alias = copy.copy(owner)
    assert alias is owner
    alias.add_node("same state")
    assert owner.has_node("same state")
    with pytest.raises(TypeError, match="cannot be deep-copied"):
        copy.deepcopy(owner)


class StrSubclass(str):
    """A string subclass must not smuggle callbacks through built-in paths."""


@pytest.mark.parametrize("repr", REPRS)
def test_adjacency_reads_match_ordinary_and_detach(repr: GraphRepr) -> None:
    owner = ConcurrentGraph(repr)
    ordinary: Graph[str] = Graph(repr)
    for graph in (owner, ordinary):
        graph.add_node("isolated")
        graph.add_edge("root", "", 0)
        graph.add_edge("root", "other", 2)
        graph.add_edge("root", "root", 7)
    for node in ("root", "", "other", "isolated"):
        assert owner.neighbors(node) == ordinary.neighbors(node)
        assert owner.neighbors_weighted(node) == ordinary.neighbors_weighted(node)
        assert owner.degree(node) == ordinary.degree(node)
    assert owner.neighbors("root") == frozenset(("", "other", "root"))
    assert owner.neighbors_weighted("root") == {"": 0, "other": 2, "root": 7}
    assert owner.degree("root") == 3
    assert owner.degree("isolated") == 0
    read = owner.neighbors_weighted("root")
    read[""] = 99
    del read["other"]
    assert owner.neighbors_weighted("root") == {"": 0, "other": 2, "root": 7}
    for name in ("neighbors", "neighbors_weighted", "degree"):
        method = getattr(owner, name)
        with pytest.raises(KeyError) as missing:
            method("missing")
        assert missing.value.args == ("missing",)

    class CallbackStr(str):
        def __hash__(self) -> int:
            raise AssertionError("user callback ran")

    for name in ("neighbors", "neighbors_weighted", "degree"):
        method = getattr(owner, name)
        with pytest.raises(TypeError, match="exact str"):
            method(CallbackStr("root"))
        with pytest.raises(TypeError, match="exact str"):
            method(3)


@pytest.mark.parametrize("repr", REPRS)
def test_exact_input_types_and_map_isolation(repr: GraphRepr) -> None:
    owner = ConcurrentGraph(repr)
    source: dict[str, PropertyValue] = {"labels": "unchanged"}
    owner.add_node("a", source)
    source["labels"] = "caller changed"
    owner.set_node_property("a", "nested-safe", 1)
    read = owner.node_properties("a")
    read["labels"] = "read changed"
    assert owner.node_properties("a") == {"labels": "unchanged", "nested-safe": 1}
    for invalid in (StrSubclass("bad"), 3):
        with pytest.raises(TypeError):
            owner.add_node(invalid)  # type: ignore[arg-type]
    invalid_bags: list[object] = [
        {"bad": []},
        [],
        {StrSubclass("key"): "value"},
    ]
    for invalid_bag in invalid_bags:
        before = owner.snapshot().nodes()
        with pytest.raises(TypeError):
            owner.add_node("new", invalid_bag)  # type: ignore[arg-type]
        assert owner.snapshot().nodes() == before


@pytest.mark.parametrize("repr", REPRS)
def test_snapshot_is_detached_and_preserves_representation_state(
    repr: GraphRepr,
) -> None:
    owner = ConcurrentGraph(repr)
    owner.set_graph_property("profile", "isolated")
    owner.add_node("a", {"metadata": "one"})
    owner.add_node("b")
    owner.add_edge("a", "b", 0, {"label": "zero"})
    owner.add_edge("a", "a", 4, {"label": "loop"})
    view = owner.snapshot()
    assert view.graph_properties() == {"profile": "isolated"}
    assert view._graph_properties is not owner._graph._graph_properties
    assert view.node_properties("a") == {"metadata": "one"}
    assert view._node_properties["a"] is not owner._graph._node_properties["a"]
    edge_key = frozenset(("a", "b"))
    loop_key = frozenset(("a",))
    assert (
        view._edge_properties[edge_key] is not owner._graph._edge_properties[edge_key]
    )
    assert view._edge_properties[edge_key] == {"label": "zero", "weight": 0}
    assert view._edge_properties[loop_key] == {"label": "loop", "weight": 4}
    if repr is GraphRepr.ADJACENCY_LIST:
        assert view._adj["a"]["b"] == 0
        assert view._adj["a"]["a"] == 4
    else:
        assert view._matrix[0][1] == 0
        assert view._matrix[0][0] == 4
    view.set_node_property("a", "metadata", "snapshot changed")
    view.set_graph_property("profile", "snapshot changed")
    owner.add_node("later")
    assert owner.node_properties("a")["metadata"] == "one"
    assert owner.graph_properties()["profile"] == "isolated"
    assert "later" not in view.nodes()


def test_matrix_snapshot_copies_zero_weight_presence_sidecar() -> None:
    owner = ConcurrentGraph(GraphRepr.ADJACENCY_MATRIX)
    owner.add_edge("left", "right", 0)

    view = owner.snapshot()

    assert view._present == [[False, True], [True, False]]
    assert view.has_edge("left", "right")
    assert view.edge_weight("left", "right") == 0
    assert view.edges() == frozenset({("left", "right", 0.0)})
    assert view.neighbors("left") == frozenset({"right"})
    assert view.neighbors_weighted("left") == {"right": 0.0}


@pytest.mark.parametrize("repr", REPRS)
def test_atomic_edge_and_metadata_snapshot_schedule(repr: GraphRepr) -> None:
    owner = ConcurrentGraph(repr)
    writer_started = threading.Event()
    reader_started = threading.Event()
    writer_finished = threading.Event()
    reader_finished = threading.Event()
    observed: list[Graph[str]] = []

    def writer() -> None:
        writer_started.set()
        owner.add_edge("left", "right", 7, {"tag": "complete"})
        writer_finished.set()

    def reader() -> None:
        reader_started.set()
        observed.append(owner.snapshot())
        reader_finished.set()

    with owner._lock:
        write_thread = threading.Thread(target=writer)
        read_thread = threading.Thread(target=reader)
        write_thread.start()
        read_thread.start()
        assert writer_started.wait(2)
        assert reader_started.wait(2)
        assert not writer_finished.is_set()
        assert not reader_finished.is_set()
    write_thread.join(2)
    read_thread.join(2)
    assert not write_thread.is_alive()
    assert not read_thread.is_alive()
    assert len(observed) == 1
    view = observed[0]
    if view.has_edge("left", "right"):
        assert view.edge_weight("left", "right") == 7
        assert view.edge_properties("right", "left") == {
            "tag": "complete",
            "weight": 7,
        }
    else:
        assert view.nodes() == frozenset()


def _assert_snapshot_consistent(graph: Graph[str]) -> None:
    if graph._repr is GraphRepr.ADJACENCY_LIST:
        for node, neighbours in graph._adj.items():
            for neighbour, weight in neighbours.items():
                assert graph._adj[neighbour][node] == weight
    else:
        for i, row in enumerate(graph._matrix):
            for j, weight in enumerate(row):
                assert graph._matrix[j][i] == weight
    for u, v, weight in graph.edges():
        properties = graph.edge_properties(u, v)
        assert properties["weight"] == weight
        assert isinstance(properties.get("batch"), int)


@pytest.mark.parametrize("repr", REPRS)
def test_repeated_snapshots_during_one_writer(repr: GraphRepr) -> None:
    owner = ConcurrentGraph(repr)
    reader_count = 3
    start = threading.Barrier(reader_count + 2)
    each_snapshot = threading.Barrier(reader_count + 1)
    writer_active = threading.Event()
    overlap_seen: list[bool] = []
    failures: list[BaseException] = []
    result_lock = threading.Lock()
    failure_lock = threading.Lock()

    def record_failure(error: BaseException) -> None:
        with failure_lock:
            failures.append(error)

    def writer() -> None:
        try:
            writer_active.set()
            start.wait(timeout=3)
            for index in range(24):
                owner.add_edge(f"u{index}", f"v{index}", index + 1, {"batch": index})
                each_snapshot.wait(timeout=3)
                each_snapshot.wait(timeout=3)
        except BaseException as error:
            record_failure(error)
        finally:
            writer_active.clear()

    def reader() -> None:
        try:
            start.wait(timeout=3)
            for _ in range(24):
                each_snapshot.wait(timeout=3)
                with result_lock:
                    overlap_seen.append(writer_active.is_set())
                _assert_snapshot_consistent(owner.snapshot())
                each_snapshot.wait(timeout=3)
        except BaseException as error:
            record_failure(error)

    threads = [threading.Thread(target=writer)] + [
        threading.Thread(target=reader) for _ in range(reader_count)
    ]
    for thread in threads:
        thread.start()
    start.wait(timeout=3)
    for thread in threads:
        thread.join(timeout=5)
        assert not thread.is_alive()
    assert not failures
    assert len(overlap_seen) == reader_count * 24
    assert all(overlap_seen)


def _observed_snapshot(
    graph: Graph[str],
) -> tuple[frozenset[str], frozenset[tuple[object, ...]]]:
    edges = frozenset(
        (u, v, weight, tuple(sorted(graph.edge_properties(u, v).items())))
        for u, v, weight in graph.edges()
    )
    return graph.nodes(), edges


def _initial_history_model() -> tuple[
    set[str], dict[tuple[str, str], dict[str, object]]
]:
    return {"a", "b"}, {("a", "b"): {"tag": "initial", "weight": 1.0}}


def _apply_history_model(
    operation: str,
    nodes: set[str],
    edges: dict[tuple[str, str], dict[str, object]],
) -> object | None:
    if operation == "add":
        nodes.update(("b", "c"))
        edges[("b", "c")] = {"tag": "new", "weight": 7}
    elif operation == "remove":
        edges.pop(("a", "b"), None)
    elif operation == "read":
        return ("b", "c") in edges
    else:
        edge_view = frozenset(
            (u, v, props["weight"], tuple(sorted(props.items())))
            for (u, v), props in edges.items()
        )
        return frozenset(nodes), edge_view
    return None


def _history_is_linearizable(history: list[dict[str, object]]) -> bool:
    """Enumerate the tiny history, retaining response-before-call order."""
    before: set[tuple[str, str]] = set()
    for left in history:
        for right in history:
            if cast(int, left["response"]) < cast(int, right["invocation"]):
                before.add((str(left["name"]), str(right["name"])))
    for ordered in itertools.permutations(history):
        names = [str(item["name"]) for item in ordered]
        if any(names.index(left) > names.index(right) for left, right in before):
            continue
        nodes, edges = _initial_history_model()
        valid = True
        for item in ordered:
            result = _apply_history_model(str(item["name"]), nodes, edges)
            if item["name"] in ("read", "snapshot") and result != item["result"]:
                valid = False
                break
        if valid:
            return True
    return False


@pytest.mark.parametrize("repr", REPRS)
def test_bounded_concurrent_history_matches_sequential_permutation(
    repr: GraphRepr,
) -> None:
    owner = ConcurrentGraph(repr)
    owner.add_edge("a", "b", 1, {"tag": "initial"})
    gate = threading.Barrier(5)
    clock_lock = threading.Lock()
    history_lock = threading.Lock()
    tick = 0
    history: list[dict[str, object]] = []

    def stamp() -> int:
        nonlocal tick
        with clock_lock:
            tick += 1
            return tick

    calls: dict[str, Callable[[], object]] = {
        "add": lambda: owner.add_edge("b", "c", 7, {"tag": "new"}),
        "remove": lambda: owner.remove_edge("a", "b"),
        "read": lambda: owner.has_edge("b", "c"),
        "snapshot": lambda: _observed_snapshot(owner.snapshot()),
    }

    def invoke(name: str) -> None:
        invocation = stamp()
        gate.wait(timeout=3)
        result = calls[name]()
        response = stamp()
        with history_lock:
            history.append(
                {
                    "name": name,
                    "invocation": invocation,
                    "response": response,
                    "result": result,
                }
            )

    threads = [threading.Thread(target=invoke, args=(name,)) for name in calls]
    for thread in threads:
        thread.start()
    gate.wait(timeout=3)
    for thread in threads:
        thread.join(timeout=5)
        assert not thread.is_alive()
    assert len(history) == 4
    assert _history_is_linearizable(history)

    # A read that returned false before insertion began cannot truthfully
    # return true; the sequential permutation oracle must reject that claim.
    negative = [
        {"name": "read", "invocation": 1, "response": 2, "result": True},
        {"name": "add", "invocation": 3, "response": 4, "result": None},
    ]
    assert not _history_is_linearizable(negative)


def _model_fuzz(data: bytes) -> None:
    """Replay a compact mutation ledger against the sequential reference."""
    if len(data) > 48:
        data = data[:48]
    for repr in REPRS:
        owner = ConcurrentGraph(repr)
        model: Graph[str] = Graph(repr)
        for index in range(0, len(data) - 1, 2):
            op = data[index] % 4
            left = chr(ord("a") + data[index + 1] % 4)
            right = chr(ord("a") + (data[index + 1] // 4) % 4)
            if op == 0:
                owner.add_node(left, {"v": data[index]})
                model.add_node(left, {"v": data[index]})
            elif op == 1:
                owner.add_edge(left, right, data[index] % 5, {"v": data[index + 1]})
                model.add_edge(left, right, data[index] % 5, {"v": data[index + 1]})
            elif op == 2 and model.has_node(left):
                owner.set_node_property(left, "v", data[index + 1])
                model.set_node_property(left, "v", data[index + 1])
            elif (
                op == 3
                and model.has_node(left)
                and model.has_node(right)
                and model.has_edge(left, right)
            ):
                owner.remove_edge(left, right)
                model.remove_edge(left, right)
            view = owner.snapshot()
            assert view.nodes() == model.nodes()
            assert view.edges() == model.edges()
            for node in model.nodes():
                assert view.node_properties(node) == model.node_properties(node)
            for u, v, _ in model.edges():
                assert view.edge_properties(u, v) == model.edge_properties(u, v)


@pytest.mark.parametrize("seed", [b"", b"\x01\x12\x23\x34", bytes(range(48))])
def test_model_seeds(seed: bytes) -> None:
    _model_fuzz(seed)


def test_replayable_native_fuzz() -> None:
    report = fuzz_function(
        _model_fuzz,
        [b"\x01\x12\x23\x34", bytes(range(48))],
        FuzzOptions(max_iterations=80, seed=20261126, max_input_len=48),
    )
    assert report.is_clean
    assert report.iterations > 0
