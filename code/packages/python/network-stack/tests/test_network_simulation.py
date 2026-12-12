"""Conformance and boundary tests for the deterministic link simulator."""

from __future__ import annotations

import json
import random
import re
from collections.abc import Iterator
from contextlib import contextmanager
from dataclasses import asdict
from pathlib import Path
from typing import Any

import network_stack.network_simulation as simulation
from network_stack import DeterministicLink, LinkImpairment


@contextmanager
def raises(error_type: type[Exception], match: str | None = None) -> Iterator[None]:
    """Assert an exception using only the standard library."""
    try:
        yield
    except error_type as exc:
        if match is not None:
            assert re.search(match, str(exc)), f"{exc!r} does not match {match!r}"
    else:
        raise AssertionError(f"expected {error_type.__name__}")


@contextmanager
def patched_constants() -> Iterator[_Patch]:
    """Restore module constants even when a test assertion fails."""
    patcher = _Patch()
    try:
        yield patcher
    finally:
        patcher.undo()


class _Patch:
    """Small fixture helper that restores patched module constants."""

    def __init__(self) -> None:
        self._originals: list[tuple[object, str, object]] = []

    def setattr(self, target: object, name: str, value: object) -> None:
        self._originals.append((target, name, getattr(target, name)))
        setattr(target, name, value)

    def undo(self) -> None:
        for target, name, value in reversed(self._originals):
            setattr(target, name, value)
        self._originals.clear()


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
    assert set(required_case_ids).issubset(cases_by_id)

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
        with raises(ValueError):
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
    with raises(ValueError, match="pending copy limit"):
        link.send_b(b"y", LinkImpairment(copies=simulation.MAX_COPIES))
    assert (link.pending_copies, link.trace) == before
    link.send_b(b"dropped", LinkImpairment(drop=True, copies=2))
    assert link.pending_copies == simulation.MAX_COPIES
    assert link.trace[-1].sequence == 1


def test_aggregate_pending_and_trace_byte_limits_reject_atomically() -> None:
    with patched_constants() as monkeypatch:
        link = DeterministicLink()
        monkeypatch.setattr(simulation, "MAX_PENDING_FRAME_BYTES", 3)
        link.send_a(b"ab")
        before = (link.pending_copies, link.trace)
        with raises(ValueError, match="pending frame byte limit"):
            link.send_a(b"cd", LinkImpairment(copies=2))
        assert (link.pending_copies, link.trace) == before

        monkeypatch.setattr(simulation, "MAX_TRACE_FRAME_HEX_BYTES", 3)
        link.advance_to(0)
        with raises(ValueError, match="trace frame byte limit"):
            link.receive_b()
        assert (link.pending_copies, link.trace) == before


def test_trace_limit_rejects_send_and_receive_atomically() -> None:
    with patched_constants() as monkeypatch:
        link = DeterministicLink()
        link.send_a(b"ready")
        monkeypatch.setattr(simulation, "MAX_TRACE_EVENTS", len(link.trace))
        before = (link.pending_copies, link.trace)
        with raises(ValueError, match="trace event limit"):
            link.receive_b()
        assert (link.pending_copies, link.trace) == before
        with raises(ValueError, match="trace event limit"):
            link.send_a(b"unaccepted")
        assert (link.pending_copies, link.trace) == before


def test_frame_size_and_sequence_limits_are_enforced() -> None:
    link = DeterministicLink()
    with raises(ValueError, match="frame exceeds"):
        link.send_a(b"x" * (simulation.MAX_FRAME_BYTES + 1))
    assert link.trace == ()
    link._next_sequence = simulation.MAX_SEQUENCE + 1
    with raises(ValueError, match="sequence limit"):
        link.send_a(b"x")
    assert link.trace == ()


def test_invalid_endpoint_types_are_rejected() -> None:
    for endpoint in (None, "", "A", "c", True):
        with raises(ValueError, match="endpoint"):
            DeterministicLink().has_data(endpoint)  # type: ignore[arg-type]


def test_impairments_reject_bool_and_out_of_range_values() -> None:
    for kwargs in (
        {"drop": 1},
        {"delay": True},
        {"delay": -1},
        {"delay": simulation.MAX_TICK + 1},
        {"copies": False},
        {"copies": 0},
        {"copies": simulation.MAX_COPIES + 1},
    ):
        with raises(ValueError):
            LinkImpairment(**kwargs)  # type: ignore[arg-type]


def test_send_validation_does_not_consume_state() -> None:
    link = DeterministicLink()
    for frame in (bytearray(b"mutable"), memoryview(b"view"), "text"):
        with raises(ValueError, match="immutable bytes"):
            link.send_a(frame)  # type: ignore[arg-type]
        assert link.trace == ()
        assert link.pending_copies == 0
    with raises(ValueError, match="LinkImpairment"):
        link.send_a(b"ok", object())  # type: ignore[arg-type]
    assert link.trace == ()


def test_delivery_tick_overflow_is_rejected_atomically() -> None:
    link = DeterministicLink()
    link.advance_to(simulation.MAX_TICK)
    with raises(ValueError, match="delivery tick"):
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


def test_seeded_operation_sequences_match_independent_reference_oracle() -> None:
    """Replay 8,192 operations across 32 seeds against a list-based oracle."""
    campaign_seed = 0xD170000
    operations_per_seed = 256

    for offset in range(32):
        seed = campaign_seed + offset
        generator = random.Random(seed)
        link = DeterministicLink()
        now = 0
        next_sequence = 0
        pending: list[dict[str, Any]] = []
        expected_trace: list[dict[str, Any]] = []

        for step in range(operations_per_seed):
            operation = generator.choices(
                ["send", "advance", "has_data", "receive"],
                weights=[6, 2, 2, 4],
                k=1,
            )[0]
            if operation == "send":
                source = generator.choice(["a", "b"])
                receiver = "b" if source == "a" else "a"
                frame = generator.randbytes(generator.randrange(0, 13))
                dropped = generator.randrange(6) == 0
                delay = generator.randrange(0, 9)
                copies = generator.randrange(1, 5)
                impairment = LinkImpairment(drop=dropped, delay=delay, copies=copies)

                link.send(source, frame, impairment)
                expected_trace.append(
                    {
                        "event": "send",
                        "sequence": next_sequence,
                        "source": source,
                        "tick": now,
                        "drop": dropped,
                        "delay": delay,
                        "copies": copies,
                    }
                )
                if not dropped:
                    for copy_index in range(copies):
                        pending.append(
                            {
                                "receiver": receiver,
                                "frame": frame,
                                "sequence": next_sequence,
                                "copy_index": copy_index,
                                "delivery_tick": now + delay,
                            }
                        )
                next_sequence += 1
            elif operation == "advance":
                now += generator.randrange(0, 5)
                link.advance_to(now)
            elif operation == "has_data":
                receiver = generator.choice(["a", "b"])
                expected_ready = any(
                    item["receiver"] == receiver and item["delivery_tick"] <= now
                    for item in pending
                )
                assert link.has_data(receiver) is expected_ready, (
                    f"seed={seed} step={step} receiver={receiver}"
                )
            else:
                receiver = generator.choice(["a", "b"])
                ready = [
                    item
                    for item in pending
                    if item["receiver"] == receiver and item["delivery_tick"] <= now
                ]
                if not ready:
                    assert link.receive(receiver) is None, (
                        f"seed={seed} step={step} empty receive"
                    )
                else:
                    expected = min(
                        ready,
                        key=lambda item: (
                            item["delivery_tick"],
                            item["sequence"],
                            item["copy_index"],
                        ),
                    )
                    pending.remove(expected)
                    actual = link.receive(receiver)
                    assert type(actual) is bytes
                    assert actual == expected["frame"], (
                        f"seed={seed} step={step} receiver={receiver}"
                    )
                    expected_trace.append(
                        {
                            "event": "deliver",
                            "sequence": expected["sequence"],
                            "copy_index": expected["copy_index"],
                            "receiver": receiver,
                            "tick": expected["delivery_tick"],
                            "frame": expected["frame"].hex(),
                        }
                    )

            expected_pending_bytes = sum(len(item["frame"]) for item in pending)
            assert link.now == now, f"seed={seed} step={step} clock drift"
            assert link.pending_copies == len(pending), (
                f"seed={seed} step={step} pending count drift"
            )
            assert link._pending_frame_bytes == expected_pending_bytes, (
                f"seed={seed} step={step} pending byte drift"
            )
            assert len(link.trace) == len(expected_trace), (
                f"seed={seed} step={step} trace count drift"
            )

        assert _trace_as_json(link) == expected_trace, f"seed={seed} trace mismatch"


def test_generated_invalid_inputs_leave_state_unchanged() -> None:
    """Fuzz 512 malformed operations with stable seed and atomicity checks."""
    campaign_seed = 0xBAD170
    generator = random.Random(campaign_seed)
    bad_endpoints: list[object] = [None, "", "A", "c", b"a", True]
    bad_frames: list[object] = [bytearray(b"x"), memoryview(b"x"), "x", None]
    bad_ticks: list[object] = [
        -1,
        simulation.MAX_TICK + 1,
        True,
        1.0,
        "1",
        None,
    ]

    for attempt in range(512):
        link = DeterministicLink()
        link.send_a(b"resident")
        if generator.randrange(8) == 0:
            link.advance_to(1)
        kind = generator.randrange(6)
        if kind == 5:
            link.advance_to(2)
        before = (
            link.now,
            link.pending_copies,
            link._pending_frame_bytes,
            link._next_sequence,
            link.trace,
        )
        with raises(ValueError):
            if kind == 0:
                link.advance_to(generator.choice(bad_ticks))  # type: ignore[arg-type]
            elif kind == 1:
                link.has_data(generator.choice(bad_endpoints))  # type: ignore[arg-type]
            elif kind == 2:
                link.receive(generator.choice(bad_endpoints))  # type: ignore[arg-type]
            elif kind == 3:
                link.send_a(generator.choice(bad_frames))  # type: ignore[arg-type]
            elif kind == 4:
                invalid_fields: list[dict[str, object]] = [
                    {"delay": True},
                    {"delay": -1},
                    {"copies": 0},
                    {"copies": False},
                    {"drop": 1},
                ]
                LinkImpairment(**generator.choice(invalid_fields))  # type: ignore[arg-type]
            else:
                link.advance_to(1)
        after = (
            link.now,
            link.pending_copies,
            link._pending_frame_bytes,
            link._next_sequence,
            link.trace,
        )
        assert after == before, f"seed={campaign_seed} attempt={attempt} mutated state"


def test_generated_resource_caps_reject_without_partial_mutation() -> None:
    """Run 128 seeded cases across queue-count, queue-byte, and trace caps."""
    with patched_constants() as monkeypatch:
        campaign_seed = 0xCA9170
        generator = random.Random(campaign_seed)

        for attempt in range(32):
            queue_limit = generator.randrange(4, 24)
            monkeypatch.setattr(simulation, "MAX_PENDING_COPIES", queue_limit)
            monkeypatch.setattr(simulation, "MAX_PENDING_FRAME_BYTES", 10_000)
            monkeypatch.setattr(simulation, "MAX_TRACE_EVENTS", 10_000)
            link = DeterministicLink()
            while True:
                before = (
                    link.pending_copies,
                    link._pending_frame_bytes,
                    link._next_sequence,
                    link.trace,
                )
                copies = generator.randrange(1, 5)
                frame = generator.randbytes(generator.randrange(1, 5))
                if before[0] + copies > queue_limit:
                    with raises(ValueError, match="pending copy limit"):
                        link.send_a(frame, LinkImpairment(copies=copies))
                    assert (
                        link.pending_copies,
                        link._pending_frame_bytes,
                        link._next_sequence,
                        link.trace,
                    ) == before, (
                        f"seed={campaign_seed + attempt} queue cap partial mutation"
                    )
                    break
                link.send_a(frame, LinkImpairment(copies=copies))

        for attempt in range(32):
            byte_limit = generator.randrange(4, 80)
            monkeypatch.setattr(simulation, "MAX_PENDING_COPIES", 10_000)
            monkeypatch.setattr(simulation, "MAX_PENDING_FRAME_BYTES", byte_limit)
            monkeypatch.setattr(simulation, "MAX_TRACE_EVENTS", 10_000)
            link = DeterministicLink()
            while True:
                before = (
                    link.pending_copies,
                    link._pending_frame_bytes,
                    link._next_sequence,
                    link.trace,
                )
                frame = generator.randbytes(generator.randrange(1, 8))
                if before[1] + len(frame) > byte_limit:
                    with raises(ValueError, match="pending frame byte limit"):
                        link.send_b(frame)
                    assert (
                        link.pending_copies,
                        link._pending_frame_bytes,
                        link._next_sequence,
                        link.trace,
                    ) == before, (
                        f"seed={campaign_seed + attempt} byte cap partial mutation"
                    )
                    break
                link.send_b(frame)

        for attempt in range(32):
            trace_limit = generator.randrange(2, 12)
            monkeypatch.setattr(simulation, "MAX_TRACE_EVENTS", trace_limit)
            link = DeterministicLink()
            for index in range(trace_limit):
                link.send_a(bytes([index]), LinkImpairment(drop=True))
            before = (link._next_sequence, link.trace, link.pending_copies)
            with raises(ValueError, match="trace event limit"):
                link.send_b(b"overflow", LinkImpairment(drop=True))
            assert (link._next_sequence, link.trace, link.pending_copies) == before, (
                f"seed={campaign_seed + attempt} trace cap partial mutation"
            )

        for attempt in range(32):
            frame = generator.randbytes(generator.randrange(1, 16))
            monkeypatch.setattr(
                simulation, "MAX_TRACE_FRAME_HEX_BYTES", len(frame) * 2 - 1
            )
            link = DeterministicLink()
            link.send_a(frame)
            before = (
                link.pending_copies,
                link._pending_frame_bytes,
                link._trace_frame_hex_bytes,
                link.trace,
            )
            with raises(ValueError, match="trace frame byte limit"):
                link.receive_b()
            assert (
                link.pending_copies,
                link._pending_frame_bytes,
                link._trace_frame_hex_bytes,
                link.trace,
            ) == before, (
                f"seed={campaign_seed + attempt} trace-byte cap partial mutation"
            )
