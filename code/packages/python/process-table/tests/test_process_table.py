"""Behavioral, boundary, and deterministic model tests for ProcessTable."""

from __future__ import annotations

import contextlib
import copy
import math
import random
from collections.abc import Callable, Iterable, Iterator
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from process_table import MAX_CAPACITY, MAX_PID, ProcessTable, ProcessTableError
from process_table.process_table import MAX_JSON_NODES, MAX_STRING_UNITS


class _ExceptionInfo:
    """Captured exception container matching ``pytest.raises(...) as caught``."""

    def __init__(self) -> None:
        self.value: Any = None


@contextlib.contextmanager
def _raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
) -> Iterator[_ExceptionInfo]:
    info = _ExceptionInfo()
    try:
        yield info
    except exc_type as exc:
        info.value = exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def _parametrize(
    argnames: str | tuple[str, ...],
    argvalues: Iterable[Any],
) -> Callable[[Callable[..., None]], Callable[..., None]]:
    cases = list(argvalues)

    def _decorator(fn: Callable[..., None]) -> Callable[..., None]:
        fn._parametrize = (argnames, cases)  # type: ignore[attr-defined]
        return fn

    return _decorator


def _code(operation: object, table: ProcessTable) -> str:
    """Return one failure code while leaving success detection explicit."""
    try:
        table.apply(operation)
    except ProcessTableError as error:
        return error.code
    raise AssertionError("operation unexpectedly succeeded")


def _snapshot_with_one_record() -> dict[str, Any]:
    table = ProcessTable(4, 8)
    table.apply({"kind": "create", "parentPid": None})
    return table.snapshot()


@_parametrize(
    ("capacity", "pid_limit", "expected"),
    [
        (None, None, "E_INVALID_CAPACITY"),
        (0, 0, "E_INVALID_CAPACITY"),
        (True, 2, "E_INVALID_CAPACITY"),
        (MAX_CAPACITY + 1, 2, "E_INVALID_CAPACITY"),
        (2, None, "E_INVALID_PID_LIMIT"),
        (2, False, "E_INVALID_PID_LIMIT"),
        (2, 1.0, "E_INVALID_PID_LIMIT"),
        (2, MAX_PID + 1, "E_INVALID_PID_LIMIT"),
    ],
)
def test_constructor_has_stable_config_errors(
    capacity: object, pid_limit: object, expected: str
) -> None:
    with _raises(ProcessTableError) as caught:
        ProcessTable(capacity, pid_limit)
    assert caught.value.code == expected


def test_create_uses_contiguous_ids_and_historical_parent_refs() -> None:
    table = ProcessTable(4, 8)
    root = table.apply({"kind": "create", "parentPid": None})
    child = table.apply({"kind": "create", "parentPid": 1})

    assert root == {
        "kind": "process.created",
        "pid": 1,
        "parentPid": None,
        "state": "created",
    }
    assert child["pid"] == 2
    assert table.next_pid == 3
    assert table.records == [
        {"pid": 1, "parentPid": None, "state": "created", "exitResult": None},
        {"pid": 2, "parentPid": 1, "state": "created", "exitResult": None},
    ]


def test_any_nonterminal_label_can_be_set_without_scheduler_policy() -> None:
    table = ProcessTable(2, 4)
    table.apply({"kind": "create", "parentPid": None})
    for state in ("ready", "running", "blocked", "created", "created"):
        effect = table.apply({"kind": "setState", "pid": 1, "state": state})
        assert effect == {
            "kind": "process.state-set",
            "pid": 1,
            "from": effect["from"],
            "to": state,
        }
        assert table.records[0]["state"] == state


def test_exited_parent_remains_a_valid_historical_reference() -> None:
    table = ProcessTable(3, 6)
    table.apply({"kind": "create", "parentPid": None})
    table.apply({"kind": "exit", "pid": 1, "result": {"status": 0}})
    child = table.apply({"kind": "create", "parentPid": 1})

    assert child["pid"] == 2
    assert child["parentPid"] == 1
    assert table.records[0]["state"] == "exited"


@_parametrize(
    ("capacity", "pid_limit", "expected"),
    [
        (1, 4, "E_CAPACITY_EXHAUSTED"),
        (3, 1, "E_PID_EXHAUSTED"),
        (1, 1, "E_PID_EXHAUSTED"),
    ],
)
def test_allocator_limits_and_precedence(
    capacity: int, pid_limit: int, expected: str
) -> None:
    table = ProcessTable(capacity, pid_limit)
    table.apply({"kind": "create", "parentPid": None})
    before = table.snapshot()

    assert _code({"kind": "create", "parentPid": None}, table) == expected
    assert table.snapshot() == before
    if capacity == 1 and pid_limit > 1:
        assert table.next_pid == 2  # full capacity does not exhaust the PID domain
    if pid_limit == 1:
        assert table.next_pid is None


def test_create_validates_parent_before_exhaustion_and_pid_domains_before_lookup() -> (
    None
):
    table = ProcessTable(1, 1)
    table.apply({"kind": "create", "parentPid": None})
    before = table.snapshot()

    assert _code({"kind": "create", "parentPid": 99}, table) == "E_PARENT_UNKNOWN"
    assert _code({"kind": "create", "parentPid": 0}, table) == "E_INVALID_REQUEST"
    assert (
        _code({"kind": "setState", "pid": 99, "state": "ready"}, table)
        == "E_PID_UNKNOWN"
    )
    assert (
        _code({"kind": "setState", "pid": 0, "state": "ready"}, table)
        == "E_INVALID_REQUEST"
    )
    assert table.snapshot() == before


def test_exit_is_terminal_and_accepts_any_finite_json_result() -> None:
    table = ProcessTable(2, 4)
    table.apply({"kind": "create", "parentPid": None})
    source = {"status": [0, {"detail": "done"}]}
    effect = table.apply({"kind": "exit", "pid": 1, "result": source})
    source["status"][1]["detail"] = "mutated input"
    effect["result"]["status"][1]["detail"] = "mutated effect"

    assert table.records[0]["exitResult"] == {"status": [0, {"detail": "done"}]}
    assert (
        _code({"kind": "setState", "pid": 1, "state": "ready"}, table)
        == "E_PROCESS_EXITED"
    )
    assert (
        _code({"kind": "exit", "pid": 1, "result": None}, table) == "E_PROCESS_EXITED"
    )


def test_reset_is_the_only_pid_reuse_boundary() -> None:
    table = ProcessTable(2, 4)
    table.apply({"kind": "create", "parentPid": None})
    table.apply({"kind": "create", "parentPid": 1})
    effect = table.apply({"kind": "reset"})
    assert effect == {"kind": "process-table.reset", "recordsDiscarded": 2}
    assert table.snapshot() == {
        "version": 1,
        "config": {"capacity": 2, "pidLimit": 4},
        "nextPid": 1,
        "records": [],
    }
    assert table.apply({"kind": "create", "parentPid": None})["pid"] == 1


@_parametrize(
    "operation",
    [
        None,
        [],
        {},
        {"kind": "create"},
        {"kind": "create", "parentPid": True},
        {"kind": "create", "parentPid": 1.5},
        {"kind": "create", "parentPid": MAX_PID + 1},
        {"kind": "create", "parentPid": None, "extra": 1},
        {"kind": "setState", "pid": True, "state": "ready"},
        {"kind": "setState", "pid": 1, "state": "unknown"},
        {"kind": "exit", "pid": 1},
        {"kind": "reset", "extra": False},
        {"kind": "unknown"},
    ],
)
def test_malformed_requests_are_atomic(operation: object) -> None:
    table = ProcessTable(2, 4)
    before = table.snapshot()
    assert _code(operation, table) == "E_INVALID_REQUEST"
    assert table.snapshot() == before


def test_record_view_and_snapshot_are_detached() -> None:
    table = ProcessTable(2, 4)
    table.apply({"kind": "create", "parentPid": None})
    table.apply({"kind": "exit", "pid": 1, "result": {"status": [1]}})

    view = table.records
    view[0]["exitResult"]["status"][0] = 2
    snapshot = table.snapshot()
    snapshot["records"][0]["exitResult"]["status"].append(3)
    assert table.records[0]["exitResult"] == {"status": [1]}


def test_snapshot_restore_is_detached_and_continuable() -> None:
    original = ProcessTable(4, 8)
    original.apply({"kind": "create", "parentPid": None})
    original.apply({"kind": "setState", "pid": 1, "state": "blocked"})
    checkpoint = original.snapshot()
    restored = ProcessTable.from_snapshot(checkpoint)
    checkpoint["records"][0]["state"] = "exited"

    assert restored.snapshot()["records"][0]["state"] == "blocked"
    suffix = [
        {"kind": "create", "parentPid": 1},
        {"kind": "exit", "pid": 2, "result": {"code": 0}},
    ]
    original_effects = [original.apply(operation) for operation in suffix]
    restored_effects = [restored.apply(operation) for operation in suffix]
    assert restored_effects == original_effects
    assert restored.snapshot() == original.snapshot()


@_parametrize(
    "mutate",
    [
        lambda value: value.update(extra=True),
        lambda value: value.update(version=2),
        lambda value: value["config"].update(capacity=0),
        lambda value: value["records"][0].update(pid=2),
        lambda value: value["records"][0].update(parentPid=1),
        lambda value: value["records"][0].update(state="waiting"),
        lambda value: value["records"][0].update(exitResult={"bad": True}),
        lambda value: value.update(nextPid=None),
        lambda value: value["config"].update(pidLimit=0),
    ],
)
def test_snapshot_rejects_impossible_state_without_repair(
    mutate: Callable[[dict[str, object]], object],
) -> None:
    source = _snapshot_with_one_record()
    mutate(source)
    with _raises(ProcessTableError) as caught:
        ProcessTable.from_snapshot(source)
    assert caught.value.code == "E_INVALID_SNAPSHOT"


def test_full_capacity_snapshot_keeps_next_pid_until_pid_limit() -> None:
    table = ProcessTable(1, 5)
    table.apply({"kind": "create", "parentPid": None})
    restored = ProcessTable.from_snapshot(table.snapshot())
    assert restored.next_pid == 2
    assert (
        _code({"kind": "create", "parentPid": None}, restored) == "E_CAPACITY_EXHAUSTED"
    )


def test_json_depth_node_utf16_and_numeric_bounds() -> None:
    table = ProcessTable(2, 4)
    before = table.snapshot()
    deep: object = None
    for _ in range(70):
        deep = [deep]
    oversized_nodes = [None] * MAX_JSON_NODES
    overlong = "x" * (MAX_STRING_UNITS + 1)
    huge_integer = 10**400
    invalid_results = [
        deep,
        oversized_nodes,
        overlong,
        huge_integer,
        math.inf,
        math.nan,
    ]

    for result in invalid_results:
        assert (
            _code({"kind": "exit", "pid": 1, "result": result}, table)
            == "E_INVALID_REQUEST"
        )
        assert table.snapshot() == before


def test_json_rejects_non_json_containers_and_oversized_containers() -> None:
    table = ProcessTable(1, 1)
    before = table.snapshot()
    invalid_results = [
        ("tuple",),
        {1: "non-string key"},
        {"x" * (MAX_STRING_UNITS + 1): None},
        [None] * (MAX_JSON_NODES + 1),
        {str(index): None for index in range(MAX_JSON_NODES + 1)},
    ]
    for result in invalid_results:
        assert (
            _code({"kind": "exit", "pid": 1, "result": result}, table)
            == "E_INVALID_REQUEST"
        )
        assert table.snapshot() == before


def test_snapshot_validation_rejects_malformed_top_level_and_records() -> None:
    table = ProcessTable(1, 1)
    valid = table.snapshot()
    invalid_snapshots: list[object] = [None]
    not_array = copy.deepcopy(valid)
    not_array["records"] = None
    invalid_snapshots.append(not_array)
    malformed_record = copy.deepcopy(valid)
    malformed_record["records"] = [None]
    invalid_snapshots.append(malformed_record)
    too_many_records = copy.deepcopy(valid)
    too_many_records["records"] = [
        {"pid": 1, "parentPid": None, "state": "created", "exitResult": None},
        {"pid": 2, "parentPid": 1, "state": "created", "exitResult": None},
    ]
    invalid_snapshots.append(too_many_records)

    for snapshot in invalid_snapshots:
        with _raises(ProcessTableError) as caught:
            ProcessTable.from_snapshot(snapshot)
        assert caught.value.code == "E_INVALID_SNAPSHOT"


def test_public_read_properties_return_config_and_fresh_views() -> None:
    table = ProcessTable(2, 3)
    assert (table.capacity, table.pid_limit, table.next_pid) == (2, 3, 1)
    assert table.records == []
    assert table.records is not table.records
    assert table.snapshot() is not table.snapshot()


def test_utf16_limit_counts_non_bmp_characters_as_two_units() -> None:
    table = ProcessTable(1, 1)
    table.apply({"kind": "create", "parentPid": None})
    exact = "😀" * (MAX_STRING_UNITS // 2)
    effect = table.apply({"kind": "exit", "pid": 1, "result": exact})
    assert effect["result"] == exact


def test_candidate_snapshot_node_overflow_is_atomic() -> None:
    seed = {
        "version": 1,
        "config": {"capacity": 2, "pidLimit": 8},
        "nextPid": 2,
        "records": [
            {
                "pid": 1,
                "parentPid": None,
                "state": "exited",
                "exitResult": [None] * 99_987,
            }
        ],
    }
    table = ProcessTable.from_snapshot(seed)
    before = table.snapshot()
    assert _code({"kind": "create", "parentPid": 1}, table) == "E_LIMIT_EXCEEDED"
    assert table.snapshot() == before


def test_small_state_space_allocator_matches_independent_count_model() -> None:
    for capacity in range(1, 4):
        for pid_limit in range(1, 4):
            table = ProcessTable(capacity, pid_limit)
            allocated = 0
            for _ in range(5):
                before = table.snapshot()
                if allocated >= pid_limit:
                    expected_error = "E_PID_EXHAUSTED"
                elif allocated >= capacity:
                    expected_error = "E_CAPACITY_EXHAUSTED"
                else:
                    expected_error = None
                if expected_error is None:
                    effect = table.apply({"kind": "create", "parentPid": None})
                    allocated += 1
                    assert effect["pid"] == allocated
                    assert table.next_pid == (
                        None if allocated == pid_limit else allocated + 1
                    )
                else:
                    assert (
                        _code({"kind": "create", "parentPid": None}, table)
                        == expected_error
                    )
                    assert table.snapshot() == before
                assert (
                    ProcessTable.from_snapshot(table.snapshot()).snapshot()
                    == table.snapshot()
                )


def test_seeded_operation_sequences_restore_to_same_state() -> None:
    randomizer = random.Random(0x04A2026)
    table = ProcessTable(4, 6)
    history: list[dict[str, object]] = []
    for _ in range(40):
        kind = randomizer.choice(("create", "setState", "exit", "reset"))
        if kind == "create":
            parent = randomizer.choice([None, *range(1, 8)])
            operation: dict[str, object] = {"kind": kind, "parentPid": parent}
        elif kind == "setState":
            operation = {
                "kind": kind,
                "pid": randomizer.randrange(0, 8),
                "state": randomizer.choice(("created", "ready", "blocked", "bad")),
            }
        elif kind == "exit":
            operation = {
                "kind": kind,
                "pid": randomizer.randrange(0, 8),
                "result": {"value": randomizer.randrange(0, 10)},
            }
        else:
            operation = {"kind": "reset"}

        before = table.snapshot()
        try:
            table.apply(operation)
        except ProcessTableError:
            assert table.snapshot() == before
        history.append(operation)
        restored = ProcessTable(4, 6)
        for previous in history:
            with contextlib.suppress(ProcessTableError):
                restored.apply(previous)
        assert restored.snapshot() == table.snapshot()


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all process-table tests into a deterministic ``Suite``."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if not (name.startswith("test_") and callable(obj)):
            continue
        param = getattr(obj, "_parametrize", None)
        if param is None:
            suite.add(name, _wrap(obj))
            continue
        argnames, cases = param
        multi = isinstance(argnames, (tuple, list)) or (
            isinstance(argnames, str) and "," in argnames
        )
        for idx, case in enumerate(cases):
            if multi:

                def _call_multi(
                    fn: Callable[..., None] = obj, args: tuple[Any, ...] = tuple(case)
                ) -> None:
                    fn(*args)

                suite.add(f"{name}-{idx}", _wrap(_call_multi))
            else:

                def _call_single(
                    fn: Callable[..., None] = obj, arg: object = case
                ) -> None:
                    fn(arg)

                suite.add(f"{name}-{idx}", _wrap(_call_single))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
