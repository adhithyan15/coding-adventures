"""Deterministic checks for the bounded Actor scheduling comparison."""

import json

from coding_adventures_test_bootstrap import PASS, Suite, raises, run_main

from actor_experiment_adj import render_from
from actor_scheduling_experiment import (
    ActorSpec,
    Policy,
    ScriptExhaustedError,
    Spawn,
    Workload,
    build_workloads,
    render_report,
    run,
    validate_trace,
)


def pinned_h8_comparison(_ctx):
    workload = Workload(
        "a-before-b-h8-n2",
        (ActorSpec("A", (("A",),) * 7 + ((),)), ActorSpec("B", ((),))),
    )
    baseline = run(workload, Policy.RESTART_FIRST)
    candidate = run(workload, Policy.SNAPSHOT_ROUND)
    assert baseline.order == tuple("A" * 8 + "B")
    assert candidate.order[0:2] == ("A", "B")
    assert baseline.first_rank["B"] == 9
    assert candidate.first_rank["B"] == 2
    assert baseline.deliveries == candidate.deliveries == 9
    assert baseline.final_state == candidate.final_state
    assert baseline.copied_entries == 20
    assert baseline.eligibility_probes == 12
    assert candidate.copied_entries == 18
    assert candidate.eligibility_probes == 18
    assert baseline.max_intervening_while_ready["B"] == 8
    assert candidate.max_intervening_while_ready["B"] == 1
    return PASS


def workloads_keep_controls_and_counters_visible(_ctx):
    workloads = build_workloads()
    assert len(workloads) >= 20
    ids = {workload.identifier for workload in workloads}
    assert "idle-prefix-n16-h8" in ids
    assert "tail-only-n128-h64" in ids
    assert "all-ready-n128" in ids
    for workload in workloads:
        for policy in Policy:
            result = run(workload, policy)
            assert result.deliveries <= workload.delivery_limit
            assert result.rounds >= 1
            assert result.copied_entries >= 0
            assert result.eligibility_probes >= 0
            assert result.event_log
            assert result.final_mailboxes == ((),) * len(workload.actors)
    report = json.loads(render_report())
    assert report["matrix_cases_run"] == len(workloads)
    assert report["policy_runs_evaluated"] == len(workloads) * len(Policy)
    assert report["reported_cases"] == len(report["cases"]) == 8
    return PASS


def semantics_and_negative_controls(_ctx):
    workload = Workload(
        "causal-fifo",
        (ActorSpec("A", (("A",), ())), ActorSpec("B", ((),))),
    )
    result = run(workload, Policy.SNAPSHOT_ROUND)
    sends = [event for event in result.event_log if event["kind"] == "send"]
    receives = [event for event in result.event_log if event["kind"] == "receive"]
    assert len(sends) == len(receives) == 3
    assert result.order == ("A", "B", "A")
    assert result.final_state == (("A", 2), ("B", 1))
    validate_trace(result.event_log, ("A", "B"), ("A", "B"), result.final_mailboxes)

    unfair_restart = run(workload, Policy.RESTART_FIRST)
    assert unfair_restart.first_rank["B"] == 3
    assert unfair_restart.deliveries == 3
    runaway = Workload(
        "bounded-self-send",
        (ActorSpec("A", (("A",),) * 99 + ((),)), ActorSpec("B", ((),))),
        delivery_limit=3,
    )
    with raises(RuntimeError):
        run(runaway, Policy.SNAPSHOT_ROUND)
    with raises(ValueError):
        Workload("bad-target", (ActorSpec("bad", (("missing",),)),))
    with raises(ValueError):
        Workload(
            "not-created-yet",
            (ActorSpec("A", (("C",),)),),
            spawns=(Spawn("A", 1, ActorSpec("C", ((),))),),
        )
    exhausted = Workload(
        "script-exhausted",
        (ActorSpec("A", (("B", "B"),)), ActorSpec("B", ((),))),
    )
    with raises(ScriptExhaustedError):
        run(exhausted, Policy.SNAPSHOT_ROUND)
    empty = run(Workload("empty", (ActorSpec("idle", ()),)), Policy.SNAPSHOT_ROUND)
    assert empty.deliveries == 0 and empty.rounds == 1 and not empty.event_log
    return PASS


def fifo_stop_and_next_round_creation(_ctx):
    fifo = Workload(
        "two-arrivals",
        (
            ActorSpec("A", (("B", "B"),)),
            ActorSpec("B", ((), (), ())),
        ),
    )
    result = run(fifo, Policy.SNAPSHOT_ROUND)
    receives = [event for event in result.event_log if event["kind"] == "receive"]
    b_messages = [event["message"] for event in receives if event["target"] == "B"]
    validate_trace(result.event_log, ("A", "B"), ("A", "B"), result.final_mailboxes)
    bad_events = list(result.event_log)
    b_indices = [
        index
        for index, event in enumerate(bad_events)
        if event["kind"] == "receive" and event["target"] == "B"
    ]
    bad_events[b_indices[1]], bad_events[b_indices[2]] = bad_events[b_indices[2]], bad_events[b_indices[1]]
    with raises(ValueError):
        validate_trace(tuple(bad_events), ("A", "B"), ("A", "B"), result.final_mailboxes)
    bad_owner = list(result.event_log)
    first_receive = next(i for i, event in enumerate(bad_owner) if event["kind"] == "receive")
    bad_owner[first_receive] = {**bad_owner[first_receive], "sender": "B"}
    with raises(ValueError):
        validate_trace(tuple(bad_owner), ("A", "B"), ("A", "B"), result.final_mailboxes)
    assert len(b_messages) == 3

    spawned = Workload(
        "child-next-round",
        (ActorSpec("A", ((),)), ActorSpec("B", ((),))),
        spawns=(Spawn("A", 1, ActorSpec("C", ((),))),),
    )
    created = run(spawned, Policy.SNAPSHOT_ROUND)
    order = [event["target"] for event in created.event_log if event["kind"] == "receive"]
    assert order == ["A", "B", "C"]
    assert created.rounds == 3

    stopped = Workload(
        "stop-with-pending",
        (ActorSpec("S", (("S", "S"), ()), stop_after=1), ActorSpec("B", ((),))),
    )
    halted = run(stopped, Policy.SNAPSHOT_ROUND)
    assert halted.final_state == (("S", 1), ("B", 1))
    assert len(halted.final_mailboxes[0]) == 2
    assert halted.order == ("S", "B")
    validate_trace(halted.event_log, ("S", "B"), halted.order, halted.final_mailboxes)
    reversed_pending = (tuple(reversed(halted.final_mailboxes[0])), halted.final_mailboxes[1])
    with raises(ValueError):
        validate_trace(halted.event_log, ("S", "B"), halted.order, reversed_pending)
    return PASS


def deterministic_bytes(_ctx):
    first = render_report().encode("utf-8")
    second = render_report().encode("utf-8")
    assert first == second
    return PASS


def numeric_prefix_cannot_impersonate_a_pinned_rank(_ctx):
    report = render_report().encode("utf-8")
    valid = b'"b_first_dispatch_rank": 9,'
    assert valid in report
    mutated = report.replace(valid, b'"b_first_dispatch_rank": 90,', 1)
    with raises(ValueError):
        render_from(mutated)
    return PASS


def mutated_scripted_turn_count_is_rejected(_ctx):
    report = render_report().encode("utf-8")
    valid = b'"scripted_turns": {\n        "A": 8,'
    assert valid in report
    mutated = report.replace(valid, b'"scripted_turns": {\n        "A": 80,', 1)
    with raises(ValueError):
        render_from(mutated)
    return PASS


if __name__ == "__main__":
    suite = Suite()
    suite.add("actor/pinned-h8-comparison", pinned_h8_comparison)
    suite.add("actor/workload-counters", workloads_keep_controls_and_counters_visible)
    suite.add("actor/semantics-negative-controls", semantics_and_negative_controls)
    suite.add("actor/fifo-stop-next-round-creation", fifo_stop_and_next_round_creation)
    suite.add("actor/deterministic-report", deterministic_bytes)
    suite.add("actor/adj-rank-anchor-rejects-numeric-prefix", numeric_prefix_cannot_impersonate_a_pinned_rank)
    suite.add("actor/adj-scripted-turns-reject-mutation", mutated_scripted_turn_count_is_rejected)
    raise SystemExit(run_main(suite))
