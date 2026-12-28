"""Finite deterministic model of retrying RPC calls and retained results."""

from __future__ import annotations

import hashlib
import json
from collections import OrderedDict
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


def _schedule_result(schedule: str, cache_capacity: int | None) -> dict[str, Any]:
    if schedule not in SCHEDULES:
        raise ValueError(f"unsupported fixed schedule: {schedule}")
    if cache_capacity is not None and cache_capacity < 1:
        raise ValueError("cache capacity must be positive")
    counter = 0
    cache: OrderedDict[tuple[str, str, int], tuple[dict[str, Any], int]] = OrderedDict()
    deliveries = handlers = committed = replies_sent = replies_received = (
        replay_hits
    ) = evictions = 0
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
        if cache_capacity is not None and IDENTITY in cache:
            cached_payload, result = cache[IDENTITY]
            if cached_payload != PAYLOAD:
                raise AssertionError("fixed schedule changed request payload")
            replay_hits += 1
            events.append({"attempt": attempt, "kind": "replay", "result": result})
        else:
            handlers += 1  # invocation begins before its modelled counter effect
            counter += 1
            committed += 1
            result = counter
            if cache_capacity is not None:
                cache[IDENTITY] = (dict(PAYLOAD), result)
                if len(cache) > cache_capacity:
                    cache.popitem(last=False)
                    evictions += 1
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
        "handler_invocations": handlers,
        "committed_increments": committed,
        "replies_sent": replies_sent,
        "replies_received": replies_received,
        "replay_hits": replay_hits,
        "cache_peak_entries": len(cache),
        "cache_end_entries": len(cache),
        "cache_evictions": evictions,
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
    counter = 0
    cache: OrderedDict[str, int] = OrderedDict()
    replay_hits = evictions = 0
    # A commits and loses its reply.
    counter += 1
    a_initial = counter
    cache["A"] = a_initial
    # B commits and returns; this evicts A only at capacity one.
    counter += 1
    b_result = counter
    cache["B"] = b_result
    if len(cache) > capacity:
        cache.popitem(last=False)
        evictions += 1
    if "A" in cache:
        replay_hits += 1
        a_retry = cache["A"]
    else:
        counter += 1
        a_retry = counter
        cache["A"] = a_retry
        if len(cache) > capacity:
            cache.popitem(last=False)
            evictions += 1
    return {
        "capacity": capacity,
        "a_initial_result": a_initial,
        "b_result": b_result,
        "a_retry_result": a_retry,
        "handler_invocations": counter,
        "committed_increments": counter,
        "effects_by_identity": {"A": 2 if a_retry != a_initial else 1, "B": 1},
        "replay_hits": replay_hits,
        "cache_end_entries": len(cache),
        "cache_evictions": evictions,
    }


def run_restart_control(persist_cache: bool) -> dict[str, Any]:
    counter = 1  # A's first invocation committed before its reply was lost.
    cache: dict[str, int] = {"A": 1}
    before = len(cache)
    if not persist_cache:
        cache = {}
    hits = int("A" in cache)
    if hits:
        result = cache["A"]
    else:
        counter += 1
        result = counter
        cache["A"] = result
    return {
        "persist_cache": persist_cache,
        "counter_before_restart": 1,
        "cache_entries_before_restart": before,
        "cache_entries_after_restart": before if persist_cache else 0,
        "committed_increments": counter,
        "retry_result": result,
        "replay_hits": hits,
        "client_outcome": "returned",
    }


def run_payload_collision() -> dict[str, Any]:
    # One invocation is committed and retained for (identity, payload A).
    old_payload = {"operation": "increment-counter", "amount": 1}
    changed_payload = {"operation": "increment-counter", "amount": 2}
    retained = (IDENTITY, old_payload, 1)
    rejected = retained[0] == IDENTITY and retained[1] != changed_payload
    return {
        "same_identity": retained[0] == IDENTITY,
        "payload_changed": retained[1] != changed_payload,
        "rejected": rejected,
        "old_result_returned": False,
        "handler_invocations": 1,
        "committed_increments": 1,
        "client_outcome": "rejected",
    }


def run_identity_scope_controls() -> dict[str, Any]:
    """Show that every identity coordinate separates a second request."""
    original = IDENTITY
    variants = {
        "client_incarnation": ("client-2", original[1], original[2]),
        "activity": (original[0], "activity-2", original[2]),
        "sequence": (original[0], original[1], original[2] + 1),
    }
    fields = ("client_incarnation", "activity", "sequence")
    result = {}
    for coordinate, second in variants.items():
        omitted_index = fields.index(coordinate)
        complete_key_matches = original == second
        omitted_key_matches = tuple(
            v for index, v in enumerate(original) if index != omitted_index
        ) == tuple(v for index, v in enumerate(second) if index != omitted_index)
        result[coordinate] = {
            "original_identity": list(original),
            "second_identity": list(second),
            "same_identity": complete_key_matches,
            "correct_key_replays": complete_key_matches,
            "key_with_coordinate_omitted_replays": omitted_key_matches,
            "distinct_request_invokes_handler": not complete_key_matches,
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
