"""Finite deterministic model of retrying RPC calls and retained results."""

from __future__ import annotations

import hashlib
import json
from collections import OrderedDict
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
REPORT_DIR = ROOT / "specs" / "data" / "papers" / "experiments" / "rpc-1984"
SCHEDULES = (
    "S",
    "DS",
    "RS",
    "DDS",
    "DRS",
    "RDS",
    "RRS",
    "DDD",
    "DDR",
    "DRD",
    "DRR",
    "RDD",
    "RDR",
    "RRD",
    "RRR",
)
IDENTITY = ("client-1", "activity-1", 1)
PAYLOAD = {"operation": "increment-counter", "amount": 1}


@dataclass
class _ServerState:
    counter: int = 0
    handler_invocations: int = 0
    committed_increments: int = 0
    replay_hits: int = 0
    cache_evictions: int = 0
    cache_peak_entries: int = 0
    cache: OrderedDict[tuple[object, ...], tuple[dict[str, Any], int]] = field(
        default_factory=OrderedDict
    )
    effects_by_identity: dict[str, int] = field(default_factory=dict)


def _identity_key(
    identity: tuple[str, str, int], omit_coordinate: str | None = None
) -> tuple[object, ...]:
    if omit_coordinate is None:
        return identity
    coordinate_indices = {"client_incarnation": 0, "activity": 1, "sequence": 2}
    if omit_coordinate not in coordinate_indices:
        raise ValueError(f"unknown identity coordinate: {omit_coordinate}")
    omitted = coordinate_indices[omit_coordinate]
    return tuple(value for index, value in enumerate(identity) if index != omitted)


def _deliver(
    state: _ServerState,
    identity: tuple[str, str, int],
    payload: dict[str, Any],
    cache_capacity: int | None,
    *,
    omit_coordinate: str | None = None,
) -> dict[str, Any]:
    """Apply one bounded request delivery and return its reply or rejection."""
    if cache_capacity is not None and cache_capacity < 1:
        raise ValueError("cache capacity must be positive")
    key = _identity_key(identity, omit_coordinate)
    if cache_capacity is not None and key in state.cache:
        cached_payload, result = state.cache[key]
        if cached_payload != payload:
            return {"status": "payload-conflict", "result": None}
        state.replay_hits += 1
        return {"status": "replay", "result": result}
    if (
        payload.get("operation") != "increment-counter"
        or type(payload.get("amount")) is not int
    ):
        raise ValueError("bounded experiment only delivers integer counter increments")
    state.handler_invocations += 1
    state.counter += payload["amount"]
    state.committed_increments += payload["amount"]
    state.effects_by_identity[identity[1]] = (
        state.effects_by_identity.get(identity[1], 0) + 1
    )
    result = state.counter
    if cache_capacity is not None:
        state.cache[key] = (dict(payload), result)
        if len(state.cache) > cache_capacity:
            state.cache.popitem(last=False)
            state.cache_evictions += 1
        state.cache_peak_entries = max(state.cache_peak_entries, len(state.cache))
    return {"status": "executed", "result": result}


def _schedule_result(schedule: str, cache_capacity: int | None) -> dict[str, Any]:
    if schedule not in SCHEDULES:
        raise ValueError(f"unsupported fixed schedule: {schedule}")
    state = _ServerState()
    deliveries = replies_sent = replies_received = 0
    events: list[dict[str, Any]] = []
    for attempt, symbol in enumerate(schedule, 1):
        events.append(
            {
                "attempt": attempt,
                "kind": "request",
                "disposition": "dropped" if symbol == "D" else "delivered",
            }
        )
        if symbol == "D":
            continue
        deliveries += 1
        transition = _deliver(state, IDENTITY, PAYLOAD, cache_capacity)
        result = transition["result"]
        if transition["status"] == "replay":
            events.append({"attempt": attempt, "kind": "replay", "result": result})
        else:
            result = transition["result"]
            events.append({"attempt": attempt, "kind": "commit", "result": result})
        replies_sent += 1
        if symbol == "S":
            replies_received += 1
            events.append(
                {"attempt": attempt, "kind": "reply-received", "result": result}
            )
    return {
        "schedule": schedule,
        "policy": "unprotected-retry"
        if cache_capacity is None
        else f"retained-result-capacity-{cache_capacity}",
        "attempts": len(schedule),
        "server_deliveries": deliveries,
        "handler_invocations": state.handler_invocations,
        "committed_increments": state.committed_increments,
        "replies_sent": replies_sent,
        "replies_received": replies_received,
        "replay_hits": state.replay_hits,
        "cache_peak_entries": state.cache_peak_entries,
        "cache_end_entries": len(state.cache),
        "cache_evictions": state.cache_evictions,
        "client_outcome": "returned" if replies_received else "unknown",
        "client_result": result if replies_received else None,
        "events": events,
    }


def run_schedule(schedule: str, cache_capacity: int | None) -> dict[str, Any]:
    """Run one fixed schedule from empty state; ``None`` disables caching."""
    return _schedule_result(schedule, cache_capacity)


def run_retention_control(capacity: int) -> dict[str, Any]:
    if capacity not in (1, 2):
        raise ValueError("retention control is defined for capacities one and two")
    state = _ServerState()
    identity_a = ("client-1", "A", 1)
    identity_b = ("client-1", "B", 1)
    a_initial = _deliver(state, identity_a, PAYLOAD, capacity)["result"]
    b_result = _deliver(state, identity_b, PAYLOAD, capacity)["result"]
    a_retry = _deliver(state, identity_a, PAYLOAD, capacity)["result"]
    return {
        "capacity": capacity,
        "a_initial_result": a_initial,
        "b_result": b_result,
        "a_retry_result": a_retry,
        "handler_invocations": state.handler_invocations,
        "committed_increments": state.committed_increments,
        "effects_by_identity": state.effects_by_identity,
        "replay_hits": state.replay_hits,
        "cache_end_entries": len(state.cache),
        "cache_evictions": state.cache_evictions,
    }


def run_restart_control(persist_cache: bool) -> dict[str, Any]:
    state = _ServerState()
    identity_a = ("client-1", "A", 1)
    first = _deliver(state, identity_a, PAYLOAD, 1)
    before = len(state.cache)
    if not persist_cache:
        state.cache.clear()
    after_restart = len(state.cache)
    result = _deliver(state, identity_a, PAYLOAD, 1)["result"]
    return {
        "persist_cache": persist_cache,
        "counter_before_restart": 1,
        "cache_entries_before_restart": before,
        "cache_entries_after_restart": after_restart,
        "cache_end_entries": len(state.cache),
        "handler_invocations": state.handler_invocations,
        "committed_increments": state.committed_increments,
        "retry_result": result,
        "replay_hits": state.replay_hits,
        "first_result": first["result"],
        "client_outcome": "returned",
    }


def run_payload_collision() -> dict[str, Any]:
    # One invocation is committed and retained for (identity, payload A).
    old_payload = {"operation": "increment-counter", "amount": 1}
    changed_payload = {"operation": "increment-counter", "amount": 2}
    state = _ServerState()
    first = _deliver(state, IDENTITY, old_payload, 1)
    retry = _deliver(state, IDENTITY, changed_payload, 1)
    rejected = retry["status"] == "payload-conflict"
    return {
        "same_identity": True,
        "payload_changed": old_payload != changed_payload,
        "rejected": rejected,
        "old_result_returned": retry["result"] is not None,
        "handler_invocations": state.handler_invocations,
        "committed_increments": state.committed_increments,
        "client_outcome": "rejected",
        "first_result": first["result"],
    }


def run_identity_scope_controls() -> dict[str, Any]:
    """Show that every identity coordinate separates a second request."""
    original = IDENTITY
    variants = {
        "client_incarnation": ("client-2", original[1], original[2]),
        "activity": (original[0], "activity-2", original[2]),
        "sequence": (original[0], original[1], original[2] + 1),
    }
    result = {}
    for coordinate, second in variants.items():
        correct = _ServerState()
        _deliver(correct, original, PAYLOAD, 1)
        correct_retry = _deliver(correct, second, PAYLOAD, 1)
        weakened = _ServerState()
        _deliver(weakened, original, PAYLOAD, 1, omit_coordinate=coordinate)
        weakened_retry = _deliver(
            weakened, second, PAYLOAD, 1, omit_coordinate=coordinate
        )
        result[coordinate] = {
            "original_identity": list(original),
            "second_identity": list(second),
            "same_identity": original == second,
            "correct_key_status": correct_retry["status"],
            "correct_handler_invocations": correct.handler_invocations,
            "correct_committed_increments": correct.committed_increments,
            "key_with_coordinate_omitted_status": weakened_retry["status"],
            "weakened_handler_invocations": weakened.handler_invocations,
            "weakened_committed_increments": weakened.committed_increments,
        }
    return result


def build_report() -> dict[str, Any]:
    return {
        "format": "rpc-retry-cache-experiment/v1",
        "identity": {
            "client_incarnation": IDENTITY[0],
            "activity": IDENTITY[1],
            "sequence": IDENTITY[2],
        },
        "payload": PAYLOAD,
        "schedules": [
            {
                "schedule": schedule,
                "baseline": run_schedule(schedule, None),
                "capacity_one": run_schedule(schedule, 1),
            }
            for schedule in SCHEDULES
        ],
        "retention": {
            "capacity_one": run_retention_control(1),
            "capacity_two": run_retention_control(2),
        },
        "restart": {
            "cache_lost": run_restart_control(False),
            "cache_restored": run_restart_control(True),
        },
        "payload_collision": run_payload_collision(),
        "identity_scope": run_identity_scope_controls(),
    }


def render_report() -> bytes:
    return (
        json.dumps(build_report(), ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    ).encode("utf-8")


def write_report(output_dir: Path = REPORT_DIR) -> tuple[Path, Path, str]:
    output_dir.mkdir(parents=True, exist_ok=True)
    report = render_report()
    digest = hashlib.sha256(report).hexdigest()
    report_path = output_dir / "report.json"
    snapshot_path = output_dir / "snapshots" / "sha256" / digest
    snapshot_path.parent.mkdir(parents=True, exist_ok=True)
    report_path.write_bytes(report)
    snapshot_path.write_bytes(report)
    return report_path, snapshot_path, digest
