"""Tests for composed policy, rollback, numeric boundaries, and restore."""

from __future__ import annotations

import re
from contextlib import contextmanager
from decimal import Decimal
from typing import TYPE_CHECKING

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main
from process_table import ProcessTable
from virtual_deadline_queue import TimerQueue

from sleeper_wakeup_profile import SleeperWakeupError, SleeperWakeupProfile

if TYPE_CHECKING:
    from collections.abc import Callable, Iterator


def make_profile(
    states: tuple[str, ...], queue_capacity: int = 4
) -> SleeperWakeupProfile:
    """Create a fresh table with the requested table-local state labels."""
    process_table = ProcessTable(len(states) + 1, 32)
    for pid, state in enumerate(states, start=1):
        process_table.apply({"kind": "create", "parentPid": None})
        process_table.apply({"kind": "setState", "pid": pid, "state": state})
    return SleeperWakeupProfile(
        process_table.snapshot(), TimerQueue(queue_capacity).snapshot()
    )


def test_sleep_then_advance_returns_ordered_effects_and_wakes() -> None:
    profile = make_profile(("ready", "running", "blocked"))

    slept = profile.apply({"kind": "process.sleep", "pid": 1, "delay": 5})
    assert slept == {
        "ok": {
            "effects": [
                {"kind": "process.blocked", "pid": 1, "from": "ready"},
                {"kind": "timer.scheduled", "timerId": 1, "deadline": 5, "pid": 1},
            ]
        }
    }
    slept_second = profile.apply({"kind": "process.sleep", "pid": 2, "delay": 5})
    assert slept_second["ok"]["effects"][1]["timerId"] == 2

    advanced = profile.apply({"kind": "clock.advance", "to": 5})
    assert advanced == {
        "ok": {
            "effects": [
                {"kind": "clock.advanced", "from": 0, "to": 5},
                {"kind": "process.woken", "pid": 1, "timerId": 1, "deadline": 5},
                {"kind": "process.woken", "pid": 2, "timerId": 2, "deadline": 5},
            ]
        }
    }
    states = [
        record["state"]
        for record in profile.snapshot()["current"]["processTable"]["records"]
    ]
    assert states == ["ready", "ready", "blocked"]


def test_capacity_rejection_discards_staged_process_change() -> None:
    profile = make_profile(("ready", "running"), queue_capacity=1)
    assert "ok" in profile.apply({"kind": "process.sleep", "pid": 1, "delay": 3})
    before = profile.snapshot()

    rejected = profile.apply({"kind": "process.sleep", "pid": 2, "delay": 1})
    assert rejected == {"error": "E_CAPACITY_EXHAUSTED", "unchanged": True}
    assert profile.snapshot() == before
    assert (
        profile.snapshot()["current"]["processTable"]["records"][1]["state"]
        == "running"
    )


def test_malformed_shape_precedes_unknown_pid_and_state_policy() -> None:
    profile = make_profile(("blocked",))
    before = profile.snapshot()
    malformed = profile.apply(
        {"kind": "process.sleep", "pid": 9, "delay": 1, "extra": True}
    )
    assert malformed == {"error": "E_INVALID_REQUEST", "unchanged": True}
    assert profile.snapshot() == before
    assert profile.apply({"kind": "process.sleep", "pid": 9, "delay": 1}) == {
        "error": "E_PID_UNKNOWN",
        "unchanged": True,
    }
    assert profile.apply({"kind": "process.sleep", "pid": 1, "delay": 1}) == {
        "error": "E_PROCESS_NOT_SLEEPABLE",
        "unchanged": True,
    }


def test_exact_integer_spellings_and_fractional_decimal_rejection() -> None:
    profile = make_profile(("ready",))
    result = profile.apply(
        {
            "kind": "process.sleep",
            "pid": Decimal("1.0"),
            "delay": Decimal("2e0"),
        }
    )
    assert result["ok"]["effects"][1]["deadline"] == 2
    before = profile.snapshot()
    assert profile.apply(
        {"kind": "clock.advance", "to": Decimal("2.0000000000000001")}
    ) == {"error": "E_INVALID_REQUEST", "unchanged": True}
    assert profile.snapshot() == before
    assert profile.apply(
        {"kind": "clock.advance", "to": Decimal("9007199254740991.1")}
    ) == {"error": "E_INVALID_REQUEST", "unchanged": True}


def test_same_time_and_backward_time_behavior() -> None:
    profile = make_profile(("blocked",))
    assert profile.apply({"kind": "clock.advance", "to": 0}) == {
        "ok": {"effects": [{"kind": "clock.advanced", "from": 0, "to": 0}]}
    }
    assert "ok" in profile.apply({"kind": "clock.advance", "to": 3})
    before = profile.snapshot()
    assert profile.apply({"kind": "clock.advance", "to": 2}) == {
        "error": "E_TIME_REVERSED",
        "unchanged": True,
    }
    assert profile.snapshot() == before
    assert profile.apply({"kind": "clock.advance", "to": -1}) == {
        "error": "E_INVALID_REQUEST",
        "unchanged": True,
    }


def test_deadline_exhaustion_rolls_back_staged_block() -> None:
    profile = make_profile(("ready",))
    assert "ok" in profile.apply({"kind": "clock.advance", "to": 9_007_199_254_740_991})
    before = profile.snapshot()
    assert profile.apply({"kind": "process.sleep", "pid": 1, "delay": 1}) == {
        "error": "E_DEADLINE_EXHAUSTED",
        "unchanged": True,
    }
    assert profile.snapshot() == before
    assert (
        profile.snapshot()["current"]["processTable"]["records"][0]["state"] == "ready"
    )


def test_restore_pending_and_post_wake_state_then_continue() -> None:
    uninterrupted = make_profile(("ready", "blocked"))
    uninterrupted.apply({"kind": "process.sleep", "pid": 1, "delay": 3})
    pending = uninterrupted.snapshot()
    pending_restored = SleeperWakeupProfile.from_snapshot(pending)
    assert pending_restored.snapshot() == pending
    assert pending_restored.apply(
        {"kind": "clock.advance", "to": 3}
    ) == uninterrupted.apply({"kind": "clock.advance", "to": 3})
    after_wake = pending_restored.snapshot()
    restored_after_wake = SleeperWakeupProfile.from_snapshot(after_wake)
    assert restored_after_wake.apply(
        {"kind": "clock.advance", "to": 4}
    ) == uninterrupted.apply({"kind": "clock.advance", "to": 4})
    assert restored_after_wake.snapshot() == uninterrupted.snapshot()


def test_returned_snapshots_and_effects_are_detached() -> None:
    profile = make_profile(("ready",))
    result = profile.apply({"kind": "process.sleep", "pid": 1, "delay": 2})
    snapshot = profile.snapshot()
    result["ok"]["effects"][0]["kind"] = "mutated"
    snapshot["current"]["processTable"]["records"][0]["state"] = "exited"
    assert (
        profile.snapshot()["current"]["processTable"]["records"][0]["state"]
        == "blocked"
    )
    assert profile.snapshot()["history"] == [
        {"kind": "process.sleep", "pid": 1, "delay": 2}
    ]


def test_restore_rejects_invalid_cross_component_associations() -> None:
    profile = make_profile(("ready",))
    profile.apply({"kind": "process.sleep", "pid": 1, "delay": 2})
    invalid = profile.snapshot()
    invalid["current"]["timerQueue"]["timers"][0]["payload"]["pid"] = 7
    with _raises(SleeperWakeupError, match="E_INVALID_SNAPSHOT"):
        SleeperWakeupProfile.from_snapshot(invalid)

    invalid_state = profile.snapshot()
    invalid_state["current"]["processTable"]["records"][0]["state"] = "ready"
    with _raises(SleeperWakeupError, match="E_INVALID_SNAPSHOT"):
        SleeperWakeupProfile.from_snapshot(invalid_state)


def test_json_limits_are_checked_on_composed_snapshots() -> None:
    from sleeper_wakeup_profile.profile import _copy_json, _InvalidJson

    with _raises(_InvalidJson):
        _copy_json([[[0]]], depth=MAX_DEPTH_FOR_TEST)
    with _raises(_InvalidJson):
        _copy_json([None] * 100_001)
    with _raises(_InvalidJson):
        _copy_json(dict.fromkeys(range(100_001), None))
    with _raises(_InvalidJson):
        _copy_json("x" * 1_000_001)


MAX_DEPTH_FOR_TEST = 65


def test_json_normalizer_rejects_non_json_nonfinite_and_oversized_values() -> None:
    from decimal import Decimal

    from sleeper_wakeup_profile.profile import _copy_json, _InvalidJson

    assert _copy_json(None) is None
    assert _copy_json(True) is True
    assert _copy_json(3) == 3
    assert _copy_json(-0.0) == 0.0
    assert _copy_json(Decimal("1.25")) == Decimal("1.25")
    with _raises(_InvalidJson):
        _copy_json(10**400)
    with _raises(_InvalidJson):
        _copy_json(float("inf"))
    with _raises(_InvalidJson):
        _copy_json(Decimal("NaN"))
    with _raises(_InvalidJson):
        _copy_json(Decimal("1e99999"))
    with _raises(_InvalidJson):
        _copy_json(object())
    cyclic: list[object] = []
    cyclic.append(cyclic)
    with _raises(_InvalidJson):
        _copy_json(cyclic)
    with _raises(_InvalidJson):
        _copy_json({1: "non-string key"})
    with _raises(_InvalidJson):
        _copy_json("x" * 1_000_001)
    with _raises(_InvalidJson):
        _copy_json({"x" * 1_000_001: None})
    with _raises(_InvalidJson):
        _copy_json(None, nodes=[100_000])


def test_constructor_normalizes_exact_process_snapshot_numbers() -> None:
    process_table = ProcessTable(2, 8)
    process_table.apply({"kind": "create", "parentPid": None})
    process_table.apply({"kind": "exit", "pid": 1, "result": {"n": 1.5}})
    snapshot = process_table.snapshot()
    snapshot["records"][0]["exitResult"]["n"] = Decimal("1.5")
    snapshot["version"] = Decimal("1.0")
    snapshot["config"]["capacity"] = Decimal("2e0")
    snapshot["config"]["pidLimit"] = Decimal("8.0")
    snapshot["nextPid"] = Decimal("2.0")
    snapshot["records"][0]["pid"] = Decimal("1.0")
    queue = TimerQueue(2).snapshot()
    profile = SleeperWakeupProfile(snapshot, queue)
    assert profile.snapshot()["initial"]["processTable"]["records"][0][
        "exitResult"
    ] == {"n": 1.5}


def test_from_snapshot_accepts_integral_decimal_fields_and_rejects_bad_shape() -> None:
    profile = make_profile(("ready",))
    profile.apply({"kind": "process.sleep", "pid": 1, "delay": 2})
    snapshot = profile.snapshot()
    snapshot["version"] = Decimal("1.0")
    for component_pair in (snapshot["initial"], snapshot["current"]):
        process = component_pair["processTable"]
        process["version"] = Decimal("1.0")
        process["config"]["capacity"] = Decimal("2.0")
        process["config"]["pidLimit"] = Decimal("32e0")
        process["nextPid"] = Decimal("2.0")
        process["records"][0]["pid"] = Decimal("1e0")
        queue = component_pair["timerQueue"]
        for key in ("version", "capacity", "now", "nextTimerId"):
            queue[key] = Decimal(str(queue[key]) + ".0")
        for timer in queue["timers"]:
            for key in ("timerId", "deadline"):
                timer[key] = Decimal(str(timer[key]) + ".0")
            timer["payload"]["pid"] = Decimal("1.0")
        for operation in queue["history"]:
            for key in ("delay", "to"):
                if key in operation:
                    operation[key] = Decimal(str(operation[key]) + ".0")
            if "payload" in operation:
                operation["payload"]["pid"] = Decimal("1.0")
    snapshot["history"][0]["pid"] = Decimal("1.0")
    snapshot["history"][0]["delay"] = Decimal("2.0")
    restored = SleeperWakeupProfile.from_snapshot(snapshot)
    assert restored.snapshot() == profile.snapshot()

    malformed = profile.snapshot()
    malformed["extra"] = True
    with _raises(SleeperWakeupError, match="E_INVALID_SNAPSHOT"):
        SleeperWakeupProfile.from_snapshot(malformed)


def test_restore_rejects_history_and_initial_queue_mismatch() -> None:
    profile = make_profile(("ready",))
    profile.apply({"kind": "process.sleep", "pid": 1, "delay": 2})
    bad_history = profile.snapshot()
    bad_history["history"].clear()
    with _raises(SleeperWakeupError, match="E_INVALID_SNAPSHOT"):
        SleeperWakeupProfile.from_snapshot(bad_history)

    bad_initial = profile.snapshot()
    bad_initial["initial"]["timerQueue"]["now"] = 1
    with _raises(SleeperWakeupError, match="E_INVALID_SNAPSHOT"):
        SleeperWakeupProfile.from_snapshot(bad_initial)


def test_internal_association_validator_rejects_duplicate_timer_owners() -> None:
    from sleeper_wakeup_profile.profile import (
        SleeperWakeupProfile as Profile,
    )
    from sleeper_wakeup_profile.profile import (
        _InvalidJson,
    )

    process_table = ProcessTable(2, 8)
    process_table.apply({"kind": "create", "parentPid": None})
    process_table.apply({"kind": "setState", "pid": 1, "state": "blocked"})
    queue = TimerQueue(2)
    queue.apply(
        {"kind": "schedule", "delay": 2, "payload": {"kind": "process.sleep", "pid": 1}}
    )
    queue.apply(
        {"kind": "schedule", "delay": 3, "payload": {"kind": "process.sleep", "pid": 1}}
    )
    with _raises(_InvalidJson):
        Profile._validate_associations(process_table, queue)


def test_invalid_initial_component_snapshots_are_rejected() -> None:
    process = ProcessTable(1, 1).snapshot()
    queue = TimerQueue(1).snapshot()
    with _raises(SleeperWakeupError, match="E_INVALID_SNAPSHOT"):
        SleeperWakeupProfile({"version": 1}, queue)
    with _raises(SleeperWakeupError, match="E_INVALID_SNAPSHOT"):
        SleeperWakeupProfile(process, {"version": 1})

    nonempty = TimerQueue(1)
    nonempty.apply({"kind": "schedule", "delay": 1, "payload": None})
    with _raises(SleeperWakeupError, match="E_INVALID_SNAPSHOT"):
        SleeperWakeupProfile(process, nonempty.snapshot())


def test_request_type_key_and_float_integer_boundaries() -> None:
    profile = make_profile(("ready",))
    malformed_requests = [
        None,
        {"kind": True, "pid": 1, "delay": 1},
        {"kind": "unknown"},
        {"kind": "process.sleep", "pid": 1},
        {"kind": "clock.advance"},
        {"kind": "process.sleep", "pid": True, "delay": 1},
        {"kind": "process.sleep", "pid": 1.5, "delay": 1},
    ]
    for request in malformed_requests:
        assert profile.apply(request) == {
            "error": "E_INVALID_REQUEST",
            "unchanged": True,
        }
    assert (
        profile.apply({"kind": "process.sleep", "pid": 1.0, "delay": 2.0})["ok"][
            "effects"
        ][1]["deadline"]
        == 2
    )


def test_advance_defensively_rejects_invalid_expired_associations() -> None:

    profile = make_profile(("ready",))
    before = profile.snapshot()
    invalid_queues = []
    wrong_tag = TimerQueue(2)
    wrong_tag.apply(
        {"kind": "schedule", "delay": 1, "payload": {"kind": "other", "pid": 1}}
    )
    invalid_queues.append(wrong_tag)
    unknown_pid = TimerQueue(2)
    unknown_pid.apply(
        {"kind": "schedule", "delay": 1, "payload": {"kind": "process.sleep", "pid": 7}}
    )
    invalid_queues.append(unknown_pid)
    runnable_pid = TimerQueue(2)
    runnable_pid.apply(
        {"kind": "schedule", "delay": 1, "payload": {"kind": "process.sleep", "pid": 1}}
    )
    invalid_queues.append(runnable_pid)

    for queue in invalid_queues:
        candidate_process = ProcessTable.from_snapshot(profile._process.snapshot())
        result = profile._advance(
            {"kind": "clock.advance", "to": 1}, candidate_process, queue
        )
        assert result == {"error": "E_INVALID_ASSOCIATION", "unchanged": True}
        assert profile.snapshot() == before


def test_association_validator_rejects_unknown_and_nonblocked_processes() -> None:
    from sleeper_wakeup_profile.profile import (
        SleeperWakeupProfile as Profile,
    )
    from sleeper_wakeup_profile.profile import (
        _InvalidJson,
    )

    process = ProcessTable(1, 8)
    process.apply({"kind": "create", "parentPid": None})
    unknown = TimerQueue(1)
    unknown.apply(
        {"kind": "schedule", "delay": 1, "payload": {"kind": "process.sleep", "pid": 2}}
    )
    with _raises(_InvalidJson):
        Profile._validate_associations(process, unknown)

    runnable = TimerQueue(1)
    runnable.apply(
        {"kind": "schedule", "delay": 1, "payload": {"kind": "process.sleep", "pid": 1}}
    )
    with _raises(_InvalidJson):
        Profile._validate_associations(process, runnable)


def test_aggregate_snapshot_limit_rejects_candidate_atomically() -> None:
    record_count = 9_996
    records = [
        {
            "pid": pid,
            "parentPid": None,
            "state": "ready" if pid == 1 else "created",
            "exitResult": None,
        }
        for pid in range(1, record_count + 1)
    ]
    process_snapshot = {
        "version": 1,
        "config": {"capacity": 10_000, "pidLimit": 10_000},
        "nextPid": record_count + 1,
        "records": records,
    }
    profile = SleeperWakeupProfile(process_snapshot, TimerQueue(1).snapshot())
    before = profile.snapshot()
    result = profile.apply({"kind": "process.sleep", "pid": 1, "delay": 1})
    assert result == {"error": "E_LIMIT_EXCEEDED", "unchanged": True}
    assert profile.snapshot() == before


def test_restore_does_not_conflate_boolean_and_numeric_exit_results() -> None:
    process_table = ProcessTable(1, 1)
    process_table.apply({"kind": "create", "parentPid": None})
    process_table.apply({"kind": "exit", "pid": 1, "result": 1})
    profile = SleeperWakeupProfile(process_table.snapshot(), TimerQueue(1).snapshot())
    invalid = profile.snapshot()
    invalid["current"]["processTable"]["records"][0]["exitResult"] = True
    with _raises(SleeperWakeupError, match="E_INVALID_SNAPSHOT"):
        SleeperWakeupProfile.from_snapshot(invalid)


@contextmanager
def _raises(
    exc_type: type[BaseException],
    match: str | None = None,
) -> Iterator[None]:
    try:
        yield
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all sleeper-wakeup-profile tests into a deterministic Suite."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if name.startswith("test_") and callable(obj):
            suite.add(name, _wrap(obj))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
