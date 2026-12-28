"""Replayable randomized histories checked against an independent graph spec."""

from __future__ import annotations

import itertools
import random
import threading
from collections.abc import Callable
from dataclasses import dataclass
from typing import cast

import pytest

from graph import ConcurrentGraph, Graph, GraphRepr

REPRS = (GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX)
type Edge = tuple[str, str]
type Outcome = tuple[str, object]
type State = tuple[frozenset[str], tuple[tuple[str, str, float, str], ...]]


@dataclass(frozen=True)
class Call:
    name: str
    args: tuple[object, ...]


@dataclass(frozen=True)
class Record:
    call: Call
    invocation: int
    response: int
    outcome: Outcome


def _edge(left: str, right: str) -> Edge:
    return (left, right) if left <= right else (right, left)


def _snapshot_state(graph: Graph[str]) -> State:
    edges = tuple(
        sorted(
            (
                *_edge(u, v),
                float(weight),
                str(graph.edge_properties(u, v).get("label", "")),
            )
            for u, v, weight in graph.edges()
        )
    )
    return graph.nodes(), edges


class SequentialSpec:
    """Small independent state machine; it never delegates to Graph."""

    def __init__(self) -> None:
        self.nodes: set[str] = set()
        self.edges: dict[Edge, tuple[float, str]] = {}

    def snapshot(self) -> State:
        edges = tuple(
            sorted(
                (u, v, weight, label) for (u, v), (weight, label) in self.edges.items()
            )
        )
        return frozenset(self.nodes), edges

    def apply(self, call: Call) -> object:
        args = call.args
        if call.name == "add_node":
            self.nodes.add(str(args[0]))
            return None
        if call.name == "add_edge":
            u, v, weight, label = args
            left, right = str(u), str(v)
            self.nodes.update((left, right))
            self.edges[_edge(left, right)] = (float(cast(float, weight)), str(label))
            return None
        if call.name == "set_weight":
            u, v, weight = args
            key = _edge(str(u), str(v))
            if key not in self.edges:
                raise KeyError(key)
            self.edges[key] = (float(cast(float, weight)), self.edges[key][1])
            return None
        if call.name == "remove_edge":
            u, v = args
            key = _edge(str(u), str(v))
            if key not in self.edges:
                raise KeyError(key)
            del self.edges[key]
            return None
        if call.name == "has_node":
            return str(args[0]) in self.nodes
        if call.name == "has_edge":
            return _edge(str(args[0]), str(args[1])) in self.edges
        if call.name == "edge_weight":
            key = _edge(str(args[0]), str(args[1]))
            if key not in self.edges:
                raise KeyError(key)
            return self.edges[key][0]
        if call.name == "snapshot":
            return self.snapshot()
        raise AssertionError(f"unknown call: {call.name}")


def _invoke(owner: ConcurrentGraph, call: Call) -> object:
    args = call.args
    if call.name == "add_node":
        owner.add_node(str(args[0]))
        return None
    if call.name == "add_edge":
        u, v, weight, label = args
        owner.add_edge(
            str(u), str(v), float(cast(float, weight)), {"label": str(label)}
        )
        return None
    if call.name == "set_weight":
        u, v, weight = args
        owner.set_edge_property(str(u), str(v), "weight", float(cast(float, weight)))
        return None
    if call.name == "remove_edge":
        owner.remove_edge(str(args[0]), str(args[1]))
        return None
    if call.name == "has_node":
        return owner.has_node(str(args[0]))
    if call.name == "has_edge":
        return owner.has_edge(str(args[0]), str(args[1]))
    if call.name == "edge_weight":
        return owner.edge_weight(str(args[0]), str(args[1]))
    if call.name == "snapshot":
        return _snapshot_state(owner.snapshot())
    raise AssertionError(f"unknown call: {call.name}")


def _outcome(function: Callable[[], object]) -> Outcome:
    try:
        return "value", function()
    except Exception as error:
        return "error", type(error).__name__


def _model_outcome(model: SequentialSpec, call: Call) -> Outcome:
    try:
        return "value", model.apply(call)
    except Exception as error:
        return "error", type(error).__name__


def _linearizable(
    history: list[Record],
    final_state: State,
    *,
    respect_realtime: bool = True,
) -> bool:
    for schedule in itertools.permutations(history):
        positions = {id(record): index for index, record in enumerate(schedule)}
        if respect_realtime and any(
            positions[id(left)] >= positions[id(right)]
            for left in history
            for right in history
            if left.response < right.invocation
        ):
            continue
        model = SequentialSpec()
        valid = True
        for record in schedule:
            outcome = _model_outcome(model, record.call)
            if outcome != record.outcome:
                valid = False
                break
        if valid and model.snapshot() == final_state:
            return True
    return False


def _run_staggered_history(owner: ConcurrentGraph, calls: list[Call]) -> list[Record]:
    """Run call 1 only after call 0 has responded, recording actual stamps."""
    if len(calls) != 2:
        raise ValueError("staggered histories contain exactly two calls")
    first_responded = threading.Event()
    clock_lock = threading.Lock()
    history_lock = threading.Lock()
    history: list[Record] = []
    tick = 0

    def stamp() -> int:
        nonlocal tick
        with clock_lock:
            tick += 1
            return tick

    def first_worker() -> None:
        call = calls[0]
        invocation = stamp()
        outcome = _outcome(lambda: _invoke(owner, call))
        response = stamp()
        with history_lock:
            history.append(Record(call, invocation, response, outcome))
        first_responded.set()

    def second_worker() -> None:
        if not first_responded.wait(timeout=3):
            raise AssertionError("first call did not respond within the bound")
        call = calls[1]
        invocation = stamp()
        outcome = _outcome(lambda: _invoke(owner, call))
        response = stamp()
        with history_lock:
            history.append(Record(call, invocation, response, outcome))

    threads = [
        threading.Thread(target=first_worker),
        threading.Thread(target=second_worker),
    ]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join(timeout=5)
        assert not thread.is_alive(), "staggered graph worker exceeded join bound"
    assert len(history) == 2
    return history


def _make_calls(seed: int) -> list[Call]:
    rng = random.Random(seed)
    nodes = "abcd"
    calls: list[Call] = []
    for index in range(4):
        left, right = rng.choice(nodes), rng.choice(nodes)
        kind = rng.randrange(9)
        if kind == 0:
            calls.append(Call("add_node", (left,)))
        elif kind in (1, 2):
            calls.append(
                Call(
                    "add_edge",
                    (left, right, float(rng.randrange(1, 10)), f"s{seed}-{index}"),
                )
            )
        elif kind == 3:
            calls.append(Call("set_weight", (left, right, rng.randrange(1, 10))))
        elif kind == 4:
            calls.append(Call("remove_edge", (left, right)))
        elif kind == 5:
            calls.append(Call("has_node", (left,)))
        elif kind == 6:
            calls.append(Call("has_edge", (left, right)))
        elif kind == 7:
            calls.append(Call("edge_weight", (left, right)))
        else:
            calls.append(Call("snapshot", ()))
    return calls


def _run_history(owner: ConcurrentGraph, calls: list[Call]) -> list[Record]:
    start = threading.Barrier(len(calls) + 1)
    clock_lock = threading.Lock()
    history_lock = threading.Lock()
    history: list[Record] = []
    tick = 0

    def stamp() -> int:
        nonlocal tick
        with clock_lock:
            tick += 1
            return tick

    def worker(call: Call) -> None:
        invocation = stamp()
        start.wait(timeout=3)
        outcome = _outcome(lambda: _invoke(owner, call))
        response = stamp()
        with history_lock:
            history.append(Record(call, invocation, response, outcome))

    threads = [threading.Thread(target=worker, args=(call,)) for call in calls]
    for thread in threads:
        thread.start()
    start.wait(timeout=3)
    for thread in threads:
        thread.join(timeout=5)
        assert not thread.is_alive(), "concurrent graph worker exceeded join bound"
    assert len(history) == len(calls)
    return history


@pytest.mark.parametrize("repr", REPRS)
@pytest.mark.parametrize("seed", [1701, 8831, 20261204, 0xC0FFEE, 91_771])
def test_seeded_concurrent_histories_are_linearizable(
    repr: GraphRepr, seed: int
) -> None:
    owner = ConcurrentGraph(repr)
    history = _run_history(owner, _make_calls(seed))
    assert _linearizable(history, _snapshot_state(owner.snapshot())), (
        f"seed={seed}, calls={history!r}"
    )


@pytest.mark.parametrize("repr", REPRS)
def test_tiny_history_enumerates_schedules_and_rejects_negative_control(
    repr: GraphRepr,
) -> None:
    owner = ConcurrentGraph(repr)
    calls = [
        Call("add_edge", ("a", "b", 3, "tiny")),
        Call("has_edge", ("a", "b")),
        Call("snapshot", ()),
        Call("set_weight", ("a", "b", 8)),
    ]
    history = _run_history(owner, calls)
    assert _linearizable(history, _snapshot_state(owner.snapshot()))
    impossible = [
        Record(Call("has_node", ("x",)), 1, 2, ("value", True)),
        Record(Call("add_node", ("x",)), 3, 4, ("value", None)),
    ]
    assert not _linearizable(impossible, (frozenset(), ()))


@pytest.mark.parametrize("repr", REPRS)
def test_staggered_history_enforces_response_before_invocation(
    repr: GraphRepr,
) -> None:
    owner = ConcurrentGraph(repr)
    history = _run_staggered_history(
        owner,
        [Call("add_node", ("x",)), Call("has_node", ("x",))],
    )
    insert, read = (
        next(record for record in history if record.call.name == "add_node"),
        next(record for record in history if record.call.name == "has_node"),
    )
    assert insert.response < read.invocation
    final_state = _snapshot_state(owner.snapshot())
    assert _linearizable(history, final_state)

    # False is consistent only if the checker illegally moves the later read
    # before the completed insertion; final-state checking alone still passes.
    impossible = [
        insert,
        Record(read.call, read.invocation, read.response, ("value", False)),
    ]
    assert _linearizable(impossible, final_state, respect_realtime=False)
    assert not _linearizable(impossible, final_state)
