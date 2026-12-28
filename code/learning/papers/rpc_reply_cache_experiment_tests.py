"""Deterministic tests for the synthetic RPC retry and response-cache model."""

import copy
import hashlib
import json
import tempfile
from pathlib import Path

from coding_adventures_test_bootstrap import PASS, Suite, raises, run_main

from rpc_experiment_adj import render_from
from rpc_reply_cache_experiment import (
    SCHEDULES,
    render_report,
    run_payload_collision,
    run_restart_control,
    run_retention_control,
    run_schedule,
    write_report,
)


EXPECTED_SCHEDULES = (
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


def independent_schedule_expectation(schedule: str, cached: bool) -> dict[str, object]:
    deliveries = sum(symbol in "RS" for symbol in schedule)
    replies_received = int(schedule.endswith("S"))
    increments = int(deliveries > 0) if cached else deliveries
    return {
        "attempts": len(schedule),
        "server_deliveries": deliveries,
        "handler_invocations": increments,
        "committed_increments": increments,
        "replies_sent": deliveries,
        "replies_received": replies_received,
        "replay_hits": max(0, deliveries - 1) if cached else 0,
        "cache_peak_entries": int(cached and deliveries > 0),
        "cache_end_entries": int(cached and deliveries > 0),
        "client_outcome": "returned" if replies_received else "unknown",
        "client_result": increments if replies_received else None,
    }


def assert_schedule_expectation(result: dict[str, object], expected: dict[str, object]) -> None:
    for key, value in expected.items():
        assert result[key] == value, f"{result['schedule']}/{result['policy']}: {key}"


def schedule_matrix_and_independent_totals(_ctx):
    assert SCHEDULES == EXPECTED_SCHEDULES
    results = [
        (run_schedule(schedule, cache_capacity=None), run_schedule(schedule, cache_capacity=1))
        for schedule in EXPECTED_SCHEDULES
    ]
    assert len(results) == 15
    for schedule, (baseline, cached) in zip(EXPECTED_SCHEDULES, results):
        assert_schedule_expectation(baseline, independent_schedule_expectation(schedule, False))
        assert_schedule_expectation(cached, independent_schedule_expectation(schedule, True))

    baseline_increments = sum(baseline["committed_increments"] for baseline, _ in results)
    cached_increments = sum(cached["committed_increments"] for _, cached in results)
    successful = sum(schedule.endswith("S") for schedule in EXPECTED_SCHEDULES)
    attempts = sum(len(schedule) for schedule in EXPECTED_SCHEDULES)
    replay_hits = sum(cached["replay_hits"] for _, cached in results)
    assert baseline_increments == 24
    assert cached_increments == 14
    assert successful == 7
    assert attempts == 41
    assert replay_hits == 10
    return PASS


def rs_and_exhausted_outcomes_are_distinct(_ctx):
    baseline_rs = run_schedule("RS", cache_capacity=None)
    cached_rs = run_schedule("RS", cache_capacity=1)
    assert baseline_rs["committed_increments"] == 2
    assert baseline_rs["client_result"] == 2
    assert cached_rs["committed_increments"] == 1
    assert cached_rs["client_result"] == 1
    assert cached_rs["replay_hits"] == 1
    assert cached_rs["replies_sent"] == 2
    assert cached_rs["replies_received"] == 1

    baseline_ddd = run_schedule("DDD", cache_capacity=None)
    cached_ddd = run_schedule("DDD", cache_capacity=1)
    baseline_rrr = run_schedule("RRR", cache_capacity=None)
    cached_rrr = run_schedule("RRR", cache_capacity=1)
    assert baseline_ddd["client_outcome"] == cached_ddd["client_outcome"] == "unknown"
    assert baseline_ddd["committed_increments"] == cached_ddd["committed_increments"] == 0
    assert baseline_rrr["client_outcome"] == cached_rrr["client_outcome"] == "unknown"
    assert baseline_rrr["committed_increments"] == 3
    assert cached_rrr["committed_increments"] == 1
    assert cached_rrr["replay_hits"] == 2
    return PASS


def cache_capacity_and_eviction_are_visible(_ctx):
    capacity_one = run_retention_control(1)
    capacity_two = run_retention_control(2)
    assert capacity_one["committed_increments"] == 3
    assert capacity_one["a_initial_result"] == 1
    assert capacity_one["b_result"] == 2
    assert capacity_one["a_retry_result"] == 3
    assert capacity_one["cache_end_entries"] == 1
    assert capacity_one["cache_evictions"] == 1

    assert capacity_two["committed_increments"] == 2
    assert capacity_two["a_initial_result"] == 1
    assert capacity_two["b_result"] == 2
    assert capacity_two["a_retry_result"] == 1
    assert capacity_two["replay_hits"] == 1
    assert capacity_two["cache_end_entries"] == 2
    assert capacity_two["cache_evictions"] == 0

    def assert_cached_value(record):
        assert record["a_retry_result"] == 1

    corrupted = copy.deepcopy(capacity_two)
    corrupted["a_retry_result"] = 2
    with raises(AssertionError):
        assert_cached_value(corrupted)
    return PASS


def restart_and_identity_limits_are_explicit(_ctx):
    lost_cache = run_restart_control(persist_cache=False)
    restored_cache = run_restart_control(persist_cache=True)
    assert lost_cache["counter_before_restart"] == 1
    assert lost_cache["cache_entries_before_restart"] == 1
    assert lost_cache["cache_entries_after_restart"] == 0
    assert lost_cache["committed_increments"] == 2
    assert lost_cache["retry_result"] == 2
    assert lost_cache["client_outcome"] == "returned"
    assert restored_cache["counter_before_restart"] == 1
    assert restored_cache["cache_entries_after_restart"] == 1
    assert restored_cache["committed_increments"] == 1
    assert restored_cache["retry_result"] == 1
    assert restored_cache["replay_hits"] == 1

    collision = run_payload_collision()
    assert collision["same_identity"] is True
    assert collision["payload_changed"] is True
    assert collision["rejected"] is True
    assert collision["old_result_returned"] is False
    assert collision["handler_invocations"] == 1
    assert collision["committed_increments"] == 1
    assert collision["client_outcome"] == "rejected"
    return PASS


def timeout_is_not_zero_effects(_ctx):
    rrr = run_schedule("RRR", cache_capacity=1)
    assert rrr["client_outcome"] == "unknown"
    assert rrr["client_result"] is None
    assert rrr["committed_increments"] == 1

    def assert_unknown_effects(result):
        assert result["client_outcome"] == "unknown"
        assert result["committed_increments"] == 1

    corrupted = copy.deepcopy(rrr)
    corrupted["committed_increments"] = 0
    with raises(AssertionError):
        assert_unknown_effects(corrupted)
    return PASS


def report_bytes_and_addressed_snapshot_are_stable(_ctx):
    first = render_report()
    second = render_report()
    assert first == second
    decoded = json.loads(first.decode("utf-8"))
    assert decoded["format"] == "rpc-retry-cache-experiment/v1"
    assert len(decoded["schedules"]) == 15
    with tempfile.TemporaryDirectory() as temporary:
        report, snapshot, digest = write_report(Path(temporary))
        assert report.read_bytes() == first
        assert snapshot.read_bytes() == first
        assert hashlib.sha256(first).hexdigest() == digest
        assert snapshot.name == digest
    return PASS


def adj_trace_uses_only_the_scoped_rs_observation(_ctx):
    report = render_report()
    dictionary, rulebook, query = render_from(report)
    digest = hashlib.sha256(report).hexdigest()
    assert "rpc_1984" not in report.decode("utf-8")
    assert "avoided_increment(1)" in query
    assert "2 - 1" in rulebook
    assert "replays_original_result" in query
    assert "every_duplicate_has_one_effect" in query
    for output in (dictionary, rulebook, query):
        assert digest in output
        assert "snapshot \"" in output
    return PASS


if __name__ == "__main__":
    suite = Suite()
    suite.add("rpc/fixed-schedules-and-independent-totals", schedule_matrix_and_independent_totals)
    suite.add("rpc/rs-and-exhausted-outcomes", rs_and_exhausted_outcomes_are_distinct)
    suite.add("rpc/capacity-and-eviction", cache_capacity_and_eviction_are_visible)
    suite.add("rpc/restart-and-identity-limits", restart_and_identity_limits_are_explicit)
    suite.add("rpc/timeout-is-not-zero-effects", timeout_is_not_zero_effects)
    suite.add("rpc/report-bytes-and-snapshot", report_bytes_and_addressed_snapshot_are_stable)
    suite.add("rpc/adj-scoped-evidence", adj_trace_uses_only_the_scoped_rs_observation)
    raise SystemExit(run_main(suite))
