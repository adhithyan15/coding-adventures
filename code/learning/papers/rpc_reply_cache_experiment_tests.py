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
    run_identity_scope_controls,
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


def assert_schedule_expectation(
    result: dict[str, object], expected: dict[str, object]
) -> None:
    for key, value in expected.items():
        assert result[key] == value, f"{result['schedule']}/{result['policy']}: {key}"


def schedule_matrix_and_independent_totals(_ctx):
    assert SCHEDULES == EXPECTED_SCHEDULES
    results = [
        (
            run_schedule(schedule, cache_capacity=None),
            run_schedule(schedule, cache_capacity=1),
        )
        for schedule in EXPECTED_SCHEDULES
    ]
    assert len(results) == 15
    for schedule, (baseline, cached) in zip(EXPECTED_SCHEDULES, results):
        assert_schedule_expectation(
            baseline, independent_schedule_expectation(schedule, False)
        )
        assert_schedule_expectation(
            cached, independent_schedule_expectation(schedule, True)
        )

    baseline_increments = sum(
        baseline["committed_increments"] for baseline, _ in results
    )
    cached_increments = sum(cached["committed_increments"] for _, cached in results)
    successful = sum(schedule.endswith("S") for schedule in EXPECTED_SCHEDULES)
    attempts = sum(len(schedule) for schedule in EXPECTED_SCHEDULES)
    replay_hits = sum(cached["replay_hits"] for _, cached in results)
    assert baseline_increments == 24
    assert cached_increments == 14
    assert successful == 7
    assert attempts == 41
    assert replay_hits == 10
    serialized = json.loads(render_report().decode("utf-8"))
    assert len(serialized["schedules"]) == 15
    for row, schedule in zip(serialized["schedules"], EXPECTED_SCHEDULES):
        assert row["schedule"] == schedule
        assert_schedule_expectation(
            row["baseline"], independent_schedule_expectation(schedule, False)
        )
        assert_schedule_expectation(
            row["capacity_one"], independent_schedule_expectation(schedule, True)
        )
    return PASS


def serialized_controls_and_identity_coordinates_are_checked(_ctx):
    document = json.loads(render_report().decode("utf-8"))
    one = document["retention"]["capacity_one"]
    two = document["retention"]["capacity_two"]
    assert (
        one["committed_increments"],
        one["handler_invocations"],
        one["a_initial_result"],
        one["b_result"],
        one["a_retry_result"],
        one["cache_end_entries"],
        one["cache_evictions"],
        one["effects_by_identity"],
    ) == (3, 3, 1, 2, 3, 1, 2, {"A": 2, "B": 1})
    assert (
        two["committed_increments"],
        two["handler_invocations"],
        two["a_initial_result"],
        two["b_result"],
        two["a_retry_result"],
        two["replay_hits"],
        two["cache_end_entries"],
        two["cache_evictions"],
        two["effects_by_identity"],
    ) == (2, 2, 1, 2, 1, 1, 2, 0, {"A": 1, "B": 1})
    lost = document["restart"]["cache_lost"]
    restored = document["restart"]["cache_restored"]
    assert (
        lost["counter_before_restart"],
        lost["cache_entries_before_restart"],
        lost["cache_entries_after_restart"],
        lost["cache_end_entries"],
        lost["committed_increments"],
        lost["retry_result"],
        lost["replay_hits"],
    ) == (1, 1, 0, 1, 2, 2, 0)
    assert (
        restored["counter_before_restart"],
        restored["cache_entries_before_restart"],
        restored["cache_entries_after_restart"],
        restored["cache_end_entries"],
        restored["committed_increments"],
        restored["retry_result"],
        restored["replay_hits"],
    ) == (1, 1, 1, 1, 1, 1, 1)
    collision = document["payload_collision"]
    assert collision["same_identity"] is True and collision["payload_changed"] is True
    assert collision["rejected"] is True and collision["old_result_returned"] is False
    assert (
        collision["handler_invocations"],
        collision["committed_increments"],
        collision["client_outcome"],
    ) == (1, 1, "rejected")
    scope = document["identity_scope"]
    assert scope == run_identity_scope_controls()
    assert set(scope) == {"client_incarnation", "activity", "sequence"}
    for item in scope.values():
        assert item["same_identity"] is False
        assert item["correct_key_status"] == "executed"
        assert item["correct_handler_invocations"] == 2
        assert item["correct_committed_increments"] == 2
        assert item["key_with_coordinate_omitted_status"] == "replay"
        assert item["weakened_handler_invocations"] == 1
        assert item["weakened_committed_increments"] == 1

    def check_claims(report):
        rows = {row["schedule"]: row for row in report["schedules"]}
        assert rows["RRR"]["capacity_one"]["client_outcome"] == "unknown"
        assert rows["RRR"]["capacity_one"]["committed_increments"] == 1
        assert report["retention"]["capacity_one"]["a_retry_result"] == 3
        assert report["retention"]["capacity_two"]["a_retry_result"] == 1

    wrong_cached_value = copy.deepcopy(document)
    wrong_cached_value["retention"]["capacity_one"]["a_retry_result"] = 2
    with raises(AssertionError):
        check_claims(wrong_cached_value)
    unknown_as_zero = copy.deepcopy(document)
    next(row for row in unknown_as_zero["schedules"] if row["schedule"] == "RRR")[
        "capacity_one"
    ]["committed_increments"] = 0
    with raises(AssertionError):
        check_claims(unknown_as_zero)
    return PASS


def rs_and_exhausted_outcomes_are_distinct(_ctx):
    with raises(ValueError):
        run_schedule(
            "SD", cache_capacity=1
        )  # Fixed schedules stop on the first returned reply.
    baseline_rs = run_schedule("RS", cache_capacity=None)
    cached_rs = run_schedule("RS", cache_capacity=1)
    assert baseline_rs["committed_increments"] == 2
    assert baseline_rs["handler_invocations"] == 2
    assert baseline_rs["client_result"] == 2
    assert cached_rs["committed_increments"] == 1
    assert cached_rs["handler_invocations"] == 1
    assert cached_rs["client_result"] == 1
    assert cached_rs["replay_hits"] == 1
    assert cached_rs["replies_sent"] == 2
    assert cached_rs["replies_received"] == 1

    baseline_ddd = run_schedule("DDD", cache_capacity=None)
    cached_ddd = run_schedule("DDD", cache_capacity=1)
    baseline_rrr = run_schedule("RRR", cache_capacity=None)
    cached_rrr = run_schedule("RRR", cache_capacity=1)
    assert baseline_ddd["client_outcome"] == cached_ddd["client_outcome"] == "unknown"
    assert (
        baseline_ddd["committed_increments"] == cached_ddd["committed_increments"] == 0
    )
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
    assert capacity_one["effects_by_identity"] == {"A": 2, "B": 1}
    assert capacity_one["cache_end_entries"] == 1
    assert capacity_one["cache_evictions"] == 2

    assert capacity_two["committed_increments"] == 2
    assert capacity_two["a_initial_result"] == 1
    assert capacity_two["b_result"] == 2
    assert capacity_two["a_retry_result"] == 1
    assert capacity_two["effects_by_identity"] == {"A": 1, "B": 1}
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
    assert lost_cache["cache_end_entries"] == 1
    assert lost_cache["committed_increments"] == 2
    assert lost_cache["handler_invocations"] == 2
    assert lost_cache["retry_result"] == 2
    assert lost_cache["client_outcome"] == "returned"
    assert restored_cache["counter_before_restart"] == 1
    assert restored_cache["cache_entries_after_restart"] == 1
    assert restored_cache["cache_end_entries"] == 1
    assert restored_cache["committed_increments"] == 1
    assert restored_cache["handler_invocations"] == 1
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


def citation_is_metadata_only_and_rights_boundary_is_pinned(_ctx):
    citation_path = (
        Path(__file__).resolve().parents[2]
        / "specs"
        / "data"
        / "papers"
        / "citations"
        / "1984-01-rpc.json"
    )
    citation = json.loads(citation_path.read_text(encoding="utf-8"))
    assert citation["doi"] == "10.1145/2080.357392"
    assert citation["pages"] == [39, 59]
    assert citation["matched_copy_identity"]["bytes"] == 1558354
    assert citation["matched_copy_identity"]["pdf_leaves"] == 21
    assert (
        citation["matched_copy_identity"]["sha256"]
        == "20982d07692fd62d199e2b3357f4578250c1e05808512966a3fce2a959eed8a1"
    )
    assert citation["claims"] == []
    assert "no PDF, OCR, excerpt" in citation["rights"]
    assert set(citation["source_urls"]) == {
        "doi",
        "crossref",
        "michigan_course_copy",
        "wisconsin_course_copy",
    }
    return PASS


def adj_trace_uses_only_the_scoped_rs_observation(_ctx):
    report = render_report()
    dictionary, rulebook, query = render_from(report)
    digest = hashlib.sha256(report).hexdigest()
    assert "baseline_rs_effects - cached_rs_effects" in rulebook
    assert "== 1" in rulebook
    assert "rs_avoids_one_increment" in query
    assert "every_duplicate_has_one_effect" in query
    assert "baseline_rs_result(2)" in query and "cached_rs_result(1)" in query
    for output in (dictionary, rulebook, query):
        assert digest in output
    assert 'snapshot "' in rulebook and 'snapshot "' in query

    document = json.loads(report.decode("utf-8"))

    def rejects(mutator):
        changed = copy.deepcopy(document)
        mutator(changed)
        changed_bytes = (
            json.dumps(changed, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
        ).encode("utf-8")
        with raises(ValueError):
            render_from(changed_bytes)

    rejects(
        lambda value: value["schedules"].append(
            copy.deepcopy(
                next(row for row in value["schedules"] if row["schedule"] == "RS")
            )
        )
    )
    rejects(
        lambda value: next(
            row for row in value["schedules"] if row["schedule"] == "RS"
        )["baseline"].__setitem__("policy", "retained-result-capacity-1")
    )
    rejects(
        lambda value: next(
            row for row in value["schedules"] if row["schedule"] == "RS"
        )["baseline"].__setitem__("handler_invocations", True)
    )
    rejects(
        lambda value: next(
            row for row in value["schedules"] if row["schedule"] == "RS"
        )["baseline"].__setitem__("client_outcome", "unknown")
    )
    rejects(
        lambda value: next(
            row for row in value["schedules"] if row["schedule"] == "RS"
        )["baseline"].__setitem__("client_result", 1)
    )
    rejects(
        lambda value: next(
            row for row in value["schedules"] if row["schedule"] == "RS"
        )["capacity_one"].__setitem__("committed_increments", 2)
    )
    rejects(
        lambda value: next(
            row for row in value["schedules"] if row["schedule"] == "RS"
        )["capacity_one"].__setitem__("client_result", "1")
    )
    rejects(
        lambda value: next(
            row for row in value["schedules"] if row["schedule"] == "RS"
        )["capacity_one"]["events"][3].__setitem__("result", 2)
    )
    return PASS


if __name__ == "__main__":
    suite = Suite()
    suite.add(
        "rpc/fixed-schedules-and-independent-totals",
        schedule_matrix_and_independent_totals,
    )
    suite.add(
        "rpc/serialized-controls-and-identity",
        serialized_controls_and_identity_coordinates_are_checked,
    )
    suite.add("rpc/rs-and-exhausted-outcomes", rs_and_exhausted_outcomes_are_distinct)
    suite.add("rpc/capacity-and-eviction", cache_capacity_and_eviction_are_visible)
    suite.add(
        "rpc/restart-and-identity-limits", restart_and_identity_limits_are_explicit
    )
    suite.add("rpc/timeout-is-not-zero-effects", timeout_is_not_zero_effects)
    suite.add(
        "rpc/report-bytes-and-snapshot", report_bytes_and_addressed_snapshot_are_stable
    )
    suite.add(
        "rpc/citation-rights-metadata",
        citation_is_metadata_only_and_rights_boundary_is_pinned,
    )
    suite.add("rpc/adj-scoped-evidence", adj_trace_uses_only_the_scoped_rs_observation)
    raise SystemExit(run_main(suite))
