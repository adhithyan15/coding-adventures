"""Conformance and boundary tests for the deterministic link simulator."""

from __future__ import annotations

import json
from dataclasses import asdict
from pathlib import Path
from typing import Any

import pytest

import network_stack.network_simulation as simulation
from network_stack import DeterministicLink, LinkImpairment


def _fixture_dir() -> Path:
    """Find the canonical repository fixtures independent of test cwd."""
    for ancestor in Path(__file__).resolve().parents:
        candidate = ancestor / "code/specs/fixtures/network-simulation-v1"
        if candidate.is_dir():
            return candidate
    raise AssertionError("could not locate network-simulation-v1 fixtures")


def _run_operation(link: DeterministicLink, operation: dict[str, Any]) -> None:
    op = operation["op"]
    if op == "send":
        link.send(
            operation["endpoint"],
            bytes.fromhex(operation["frame"]),
            LinkImpairment(**operation["impairment"]),
        )
    elif op == "advance":
        link.advance_to(operation["tick"])
    elif op == "has_data":
        actual = link.has_data(operation["endpoint"])
        assert type(actual) is bool
        assert actual is operation["expect"]
    elif op == "receive":
        actual = link.receive(operation["endpoint"])
        expected = operation["expect"]
        assert type(actual) is (bytes if expected is not None else type(None))
        assert actual == (bytes.fromhex(expected) if expected is not None else None)
    else:
        raise AssertionError(f"unknown fixture operation {op!r}")


def _trace_as_json(link: DeterministicLink) -> list[dict[str, Any]]:
    return [asdict(event) for event in link.trace]


def test_shared_valid_scenarios_and_required_case_membership() -> None:
    fixture_dir = _fixture_dir()
    schema = json.loads((fixture_dir / "schema.json").read_text(encoding="utf-8"))
    corpus = json.loads((fixture_dir / "cases.json").read_text(encoding="utf-8"))
    cases = corpus["cases"]
    cases_by_id = {case["id"]: case for case in cases}
    assert len(cases_by_id) == len(cases)
    required_case_ids = [
        "immediate_full_duplex",
        "delay_duplicate_reorder",
        "drop_and_clock_boundary",
    ]
    schema_case_ids = schema["$defs"]["validCorpus"]["properties"]["required_case_ids"][
        "const"
    ]
    assert schema_case_ids == required_case_ids
    assert corpus["required_case_ids"] == required_case_ids
    assert [case["id"] for case in cases] == required_case_ids

    for case in cases:
        link = DeterministicLink()
        for operation in case["operations"]:
            _run_operation(link, operation)
        assert link.now == case["final_tick"]
        assert _trace_as_json(link) == case["trace"]


def test_shared_invalid_scenarios_are_rejected_without_state_changes() -> None:
    corpus = json.loads((_fixture_dir() / "invalid.json").read_text(encoding="utf-8"))
    assert {case["id"] for case in corpus["invalid_cases"]} >= {
        "boolean_clock_is_not_integer",
        "backward_clock",
        "delay_overflow",
        "zero_copies",
        "boolean_copies",
        "unknown_endpoint",
        "mutable_frame",
    }
    for case in corpus["invalid_cases"]:
        assert case["expect_rejection"] is True
        link = DeterministicLink()
        for setup in case.get("setup", []):
            _run_operation(link, setup)
        operation = case["operation"]
        before = (link.now, link.pending_copies, link.trace)
        with pytest.raises(ValueError):
            if case["id"] == "mutable_frame":
                link.send("a", bytearray(b"\x00"))  # type: ignore[arg-type]
            elif operation["op"] == "advance":
                link.advance_to(operation["tick"])
            elif operation["op"] == "has_data":
                link.has_data(operation["endpoint"])
            else:
                link.send(
                    operation["endpoint"],
                    bytes.fromhex(operation["frame"]),
                    LinkImpairment(**operation["impairment"]),
                )
        assert (link.now, link.pending_copies, link.trace) == before


def test_delays_are_relative_to_send_time_and_equal_tick_order_is_stable() -> None:
    link = DeterministicLink()
    link.advance_to(3)
    link.send_a(b"late", LinkImpairment(delay=4))
    link.send_a(b"early", LinkImpairment(delay=2, copies=2))
    link.send_a(b"same tick", LinkImpairment(delay=2))
    link.advance_to(5)
    assert link.receive_b() == b"early"
    assert link.receive_b() == b"early"
    assert link.receive_b() == b"same tick"
    assert not link.has_data_for_b()
    link.advance_to(7)
    assert link.receive_b() == b"late"


def test_endpoint_specific_convenience_methods() -> None:
    link = DeterministicLink()
    link.send_b(b"toward A")
    assert link.has_data_for_a()
    assert link.receive_a() == b"toward A"
    assert not link.has_data_for_a()
    link.send_a(b"toward B")
    assert link.has_data_for_b()
    assert link.receive_b() == b"toward B"


def test_pending_limit_rejects_send_atomically_and_drop_needs_no_queue_space() -> None:
    link = DeterministicLink()
    link.send_a(b"x", LinkImpairment(copies=simulation.MAX_COPIES))
    before = (link.pending_copies, link.trace)
    with pytest.raises(ValueError, match="pending copy limit"):
        link.send_b(b"y", LinkImpairment(copies=simulation.MAX_COPIES))
    assert (link.pending_copies, link.trace) == before
    link.send_b(b"dropped", LinkImpairment(drop=True, copies=2))
    assert link.pending_copies == simulation.MAX_COPIES
    assert link.trace[-1].sequence == 1


def test_aggregate_pending_and_trace_byte_limits_reject_atomically(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    link = DeterministicLink()
    monkeypatch.setattr(simulation, "MAX_PENDING_FRAME_BYTES", 3)
    link.send_a(b"ab")
    before = (link.pending_copies, link.trace)
    with pytest.raises(ValueError, match="pending frame byte limit"):
        link.send_a(b"cd", LinkImpairment(copies=2))
    assert (link.pending_copies, link.trace) == before

    monkeypatch.setattr(simulation, "MAX_TRACE_FRAME_HEX_BYTES", 3)
    link.advance_to(0)
    with pytest.raises(ValueError, match="trace frame byte limit"):
        link.receive_b()
    assert (link.pending_copies, link.trace) == before


def test_trace_limit_rejects_send_and_receive_atomically(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    link = DeterministicLink()
    link.send_a(b"ready")
    monkeypatch.setattr(simulation, "MAX_TRACE_EVENTS", len(link.trace))
    before = (link.pending_copies, link.trace)
    with pytest.raises(ValueError, match="trace event limit"):
        link.receive_b()
    assert (link.pending_copies, link.trace) == before
    with pytest.raises(ValueError, match="trace event limit"):
        link.send_a(b"unaccepted")
    assert (link.pending_copies, link.trace) == before


def test_frame_size_and_sequence_limits_are_enforced() -> None:
    link = DeterministicLink()
    with pytest.raises(ValueError, match="frame exceeds"):
        link.send_a(b"x" * (simulation.MAX_FRAME_BYTES + 1))
    assert link.trace == ()
    link._next_sequence = simulation.MAX_SEQUENCE + 1
    with pytest.raises(ValueError, match="sequence limit"):
        link.send_a(b"x")
    assert link.trace == ()


@pytest.mark.parametrize(
    "endpoint",
    [None, "", "A", "c", True],
    ids=["none", "empty", "upper", "other", "bool"],
)
def test_invalid_endpoint_types_are_rejected(endpoint: object) -> None:
    with pytest.raises(ValueError, match="endpoint"):
        DeterministicLink().has_data(endpoint)  # type: ignore[arg-type]


@pytest.mark.parametrize(
    "kwargs",
    [
        {"drop": 1},
        {"delay": True},
        {"delay": -1},
        {"delay": simulation.MAX_TICK + 1},
        {"copies": False},
        {"copies": 0},
        {"copies": simulation.MAX_COPIES + 1},
    ],
)
def test_impairments_reject_bool_and_out_of_range_values(
    kwargs: dict[str, object],
) -> None:
    with pytest.raises(ValueError):
        LinkImpairment(**kwargs)  # type: ignore[arg-type]


def test_send_validation_does_not_consume_state() -> None:
    link = DeterministicLink()
    for frame in (bytearray(b"mutable"), memoryview(b"view"), "text"):
        with pytest.raises(ValueError, match="immutable bytes"):
            link.send_a(frame)  # type: ignore[arg-type]
        assert link.trace == ()
        assert link.pending_copies == 0
    with pytest.raises(ValueError, match="LinkImpairment"):
        link.send_a(b"ok", object())  # type: ignore[arg-type]
    assert link.trace == ()


def test_delivery_tick_overflow_is_rejected_atomically() -> None:
    link = DeterministicLink()
    link.advance_to(simulation.MAX_TICK)
    with pytest.raises(ValueError, match="delivery tick"):
        link.send_a(b"overflow", LinkImpairment(delay=1))
    assert link.now == simulation.MAX_TICK
    assert link.trace == ()


def test_trace_snapshot_and_frame_content_are_immutable() -> None:
    link = DeterministicLink()
    link.send_a(b"\x00\xff")
    snapshot = link.trace
    assert type(snapshot) is tuple
    assert link.receive_b() == b"\x00\xff"
    assert len(snapshot) == 1
    assert link.trace[-1].frame == "00ff"
