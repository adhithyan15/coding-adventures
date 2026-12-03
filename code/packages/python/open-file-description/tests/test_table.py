from __future__ import annotations

import inspect
import itertools
import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

import open_file_description.table as table_module
from open_file_description import OpenFileDescriptionError, OpenFileDescriptionTable

CONFIG = {"maxTables": 3, "maxDescriptorsPerTable": 4, "maxOpenDescriptions": 4}


def make_table() -> OpenFileDescriptionTable:
    return OpenFileDescriptionTable(CONFIG)


def ok(
    table: OpenFileDescriptionTable, request: dict[str, object]
) -> dict[str, object]:
    result = table.apply(request)
    assert "ok" in result
    return result["ok"]


def test_open_is_independent_but_dup_and_clone_share_offset() -> None:
    table = make_table()
    ok(table, {"kind": "table.create", "pid": 7})
    first = ok(table, {"kind": "open", "pid": 7, "objectId": 42})
    second = ok(table, {"kind": "open", "pid": 7, "objectId": 42})
    assert first["descriptionId"] != second["descriptionId"]
    alias = ok(table, {"kind": "dup", "pid": 7, "oldFd": first["fd"]})
    ok(table, {"kind": "table.clone", "parentPid": 7, "childPid": 8})
    advanced = ok(
        table, {"kind": "advance", "pid": 8, "fd": alias["newFd"], "bytes": 5}
    )
    assert advanced["previousOffset"] == 0 and advanced["nextOffset"] == 5
    descriptions = table.snapshot()["descriptions"]
    assert descriptions == [
        {"descriptionId": 1, "objectId": 42, "offset": 5, "refCount": 4},
        {"descriptionId": 2, "objectId": 42, "offset": 0, "refCount": 2},
    ]


def test_dup2_replacement_self_and_close_last_reference() -> None:
    table = make_table()
    ok(table, {"kind": "table.create", "pid": 1})
    ok(table, {"kind": "open", "pid": 1, "objectId": 11})
    ok(table, {"kind": "open", "pid": 1, "objectId": 22})
    replaced = ok(table, {"kind": "dup2", "pid": 1, "oldFd": 0, "newFd": 1})
    assert replaced["replaced"] is True
    assert replaced["releasedDescriptionId"] == 2
    before = table.snapshot()
    self_dup = ok(table, {"kind": "dup2", "pid": 1, "oldFd": 0, "newFd": 0})
    assert self_dup["replaced"] is False
    assert table.snapshot()["descriptions"] == before["descriptions"]
    closed = ok(table, {"kind": "close", "pid": 1, "fd": 1})
    assert closed["descriptionClosed"] is False and closed["remainingReferences"] == 1
    assert ok(table, {"kind": "close", "pid": 1, "fd": 0})["descriptionClosed"] is True
    assert table.snapshot()["descriptions"] == []


def test_invalid_request_and_semantic_failures_are_atomic(
    operation: dict[str, object], error: str
) -> None:
    table = make_table()
    before = table.snapshot()
    result = table.apply(operation)
    assert result == {"error": error, "unchanged": True}
    assert table.snapshot() == before


def test_validation_precedes_semantics_and_dup2_checks_source_before_range() -> None:
    table = make_table()
    assert table.apply({"kind": "close", "pid": True, "fd": 0})["error"] == (
        "E_INVALID_REQUEST"
    )
    assert (
        table.apply({"kind": "dup2", "pid": 3, "oldFd": 0, "newFd": 999})["error"]
        == "E_TABLE_UNKNOWN"
    )
    ok(table, {"kind": "table.create", "pid": 3})
    assert (
        table.apply({"kind": "dup2", "pid": 3, "oldFd": 0, "newFd": 999})["error"]
        == "E_FD_UNKNOWN"
    )
    ok(table, {"kind": "open", "pid": 3, "objectId": 1})
    assert (
        table.apply({"kind": "dup2", "pid": 3, "oldFd": 0, "newFd": 999})["error"]
        == "E_FD_RANGE"
    )


def test_capacity_and_candidate_rejections_preserve_state() -> None:
    table = OpenFileDescriptionTable(
        {"maxTables": 1, "maxDescriptorsPerTable": 1, "maxOpenDescriptions": 1}
    )
    ok(table, {"kind": "table.create", "pid": 1})
    assert table.apply({"kind": "table.create", "pid": 1})["error"] == "E_TABLE_EXISTS"
    assert table.apply({"kind": "table.create", "pid": 2})["error"] == "E_TABLE_LIMIT"
    ok(table, {"kind": "open", "pid": 1, "objectId": 4})
    assert table.apply({"kind": "open", "pid": 1, "objectId": 5})["error"] == (
        "E_DESCRIPTOR_LIMIT"
    )
    assert table.apply({"kind": "dup", "pid": 1, "oldFd": 0})["error"] == (
        "E_DESCRIPTOR_LIMIT"
    )
    assert (
        table.apply({"kind": "table.clone", "parentPid": 1, "childPid": 2})["error"]
        == "E_TABLE_LIMIT"
    )
    before = table.snapshot()
    assert table.apply({"kind": "table.create", "pid": 1, "x": [1]})["error"] == (
        "E_INVALID_REQUEST"
    )
    assert table.snapshot() == before


def test_offset_overflow_is_atomic_and_zero_advance_is_recorded() -> None:
    table = make_table()
    ok(table, {"kind": "table.create", "pid": 1})
    ok(table, {"kind": "open", "pid": 1, "objectId": 9})
    zero = ok(table, {"kind": "advance", "pid": 1, "fd": 0, "bytes": 0})
    assert zero["previousOffset"] == zero["nextOffset"] == 0
    ok(table, {"kind": "advance", "pid": 1, "fd": 0, "bytes": 9_007_199_254_740_991})
    before = table.snapshot()
    assert table.apply({"kind": "advance", "pid": 1, "fd": 0, "bytes": 1}) == {
        "error": "E_OFFSET_OVERFLOW",
        "unchanged": True,
    }
    assert table.snapshot() == before


def test_constructor_checks_exact_config_shape_and_range(
    config: dict[str, object] | None,
) -> None:
    with _raises(OpenFileDescriptionError, match="E_INVALID_CONFIG"):
        OpenFileDescriptionTable(config)


def test_json_shape_limits_and_unsupported_values_reject_without_mutation() -> None:
    table = make_table()
    before = table.snapshot()
    deeply_nested: object = 1
    for _ in range(66):
        deeply_nested = [deeply_nested]
    assert table.apply(deeply_nested) == {
        "error": "E_INVALID_REQUEST",
        "unchanged": True,
    }
    assert table.apply({"kind": "table.create", "pid": 1, "x": object()}) == {
        "error": "E_INVALID_REQUEST",
        "unchanged": True,
    }
    assert table.snapshot() == before


def test_restore_rejects_malformed_envelopes(
    mutate: Callable[[dict[str, Any]], None],
) -> None:
    state = make_table().snapshot()
    mutate(state)
    with _raises(OpenFileDescriptionError, match="E_INVALID_SNAPSHOT"):
        OpenFileDescriptionTable.restore(state)


def test_snapshot_is_detached_and_restore_continues_exactly() -> None:
    table = make_table()
    ok(table, {"kind": "table.create", "pid": 4})
    ok(table, {"kind": "open", "pid": 4, "objectId": 2})
    snapshot = table.snapshot()
    snapshot["tables"][0]["bindings"].clear()
    assert table.snapshot()["tables"][0]["bindings"]
    checkpoint = table.snapshot()
    restored = OpenFileDescriptionTable.restore(checkpoint)
    request = {"kind": "advance", "pid": 4, "fd": 0, "bytes": 3}
    assert restored.apply(request) == table.apply(request)
    assert restored.snapshot() == table.snapshot()


def test_restore_rejects_noncanonical_or_impossible_snapshots(
    mutate: Callable[[dict[str, Any]], None],
) -> None:
    table = make_table()
    ok(table, {"kind": "table.create", "pid": 4})
    snapshot = table.snapshot()
    mutate(snapshot)
    with _raises(OpenFileDescriptionError, match="E_INVALID_SNAPSHOT"):
        OpenFileDescriptionTable.restore(snapshot)


def test_exhaustive_small_alias_histories_match_independent_reference() -> None:
    # A deliberately small model independent of the production transition code.
    alphabet = ("open", "dup", "advance", "close")
    for sequence in itertools.product(alphabet, repeat=4):
        actual = make_table()
        expected_tables: dict[int, dict[int, int]] = {1: {}}
        expected_desc: dict[int, list[int]] = {}
        next_id = 1
        actual.apply({"kind": "table.create", "pid": 1})
        for symbol in sequence:
            if symbol == "open":
                result = actual.apply({"kind": "open", "pid": 1, "objectId": 5})
                free = next(
                    (fd for fd in range(4) if fd not in expected_tables[1]), None
                )
                if free is None or len(expected_desc) == 4:
                    assert result["error"] in {
                        "E_DESCRIPTOR_LIMIT",
                        "E_DESCRIPTION_LIMIT",
                    }
                else:
                    assert "ok" in result
                    expected_tables[1][free] = next_id
                    expected_desc[next_id] = [5, 0, 1]
                    next_id += 1
            elif symbol == "dup":
                source = min(expected_tables[1]) if expected_tables[1] else 0
                result = actual.apply({"kind": "dup", "pid": 1, "oldFd": source})
                if source not in expected_tables[1]:
                    assert result["error"] == "E_FD_UNKNOWN"
                else:
                    free = next(
                        (fd for fd in range(4) if fd not in expected_tables[1]), None
                    )
                    if free is None:
                        assert result["error"] == "E_DESCRIPTOR_LIMIT"
                    else:
                        expected_tables[1][free] = expected_tables[1][source]
                        expected_desc[expected_tables[1][source]][2] += 1
                        assert "ok" in result
            elif symbol == "advance":
                source = min(expected_tables[1]) if expected_tables[1] else 0
                result = actual.apply(
                    {"kind": "advance", "pid": 1, "fd": source, "bytes": 1}
                )
                if source not in expected_tables[1]:
                    assert result["error"] == "E_FD_UNKNOWN"
                else:
                    expected_desc[expected_tables[1][source]][1] += 1
                    assert "ok" in result
            else:
                source = min(expected_tables[1]) if expected_tables[1] else 0
                result = actual.apply({"kind": "close", "pid": 1, "fd": source})
                if source not in expected_tables[1]:
                    assert result["error"] == "E_FD_UNKNOWN"
                else:
                    description_id = expected_tables[1].pop(source)
                    expected_desc[description_id][2] -= 1
                    if expected_desc[description_id][2] == 0:
                        del expected_desc[description_id]
                    assert "ok" in result
            snap = actual.snapshot()
            assert {
                row["pid"]: {b["fd"]: b["descriptionId"] for b in row["bindings"]}
                for row in snap["tables"]
            } == expected_tables
            assert {
                row["descriptionId"]: [row["objectId"], row["offset"], row["refCount"]]
                for row in snap["descriptions"]
            } == expected_desc


def test_string_units_count_bmp_astral_and_lone_surrogates() -> None:
    assert table_module._string_units("A\u20ac") == 2
    assert table_module._string_units("\U0001f600") == 2
    assert table_module._string_units(chr(0xD800)) == 1
    assert table_module._string_units("A\U0001f600" + chr(0xD800)) == 4


def test_json_string_unit_limit_rejects_oversized_values_and_keys() -> None:
    prev = table_module.MAX_JSON_STRING_UNITS
    table_module.MAX_JSON_STRING_UNITS = 3
    try:
        assert table_module._fits_json("ABC")
        assert table_module._fits_json("\U0001f600")
        assert table_module._fits_json(chr(0xD800))
        assert not table_module._fits_json("AB\U0001f600")
        assert not table_module._fits_json("ABCD")
        assert table_module._fits_json({"A\U0001f600": None})
        assert not table_module._fits_json({"AB\U0001f600": None})
    finally:
        table_module.MAX_JSON_STRING_UNITS = prev


@contextmanager
def _raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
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
    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all open-file-description tests into one deterministic Suite."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if (
            name.startswith("test_")
            and callable(obj)
            and not inspect.signature(obj).parameters
        ):
            suite.add(name, _wrap(obj))

    invalid_cases: list[tuple[dict[str, object], str]] = [
        ({"kind": "table.create", "pid": True}, "E_INVALID_REQUEST"),
        ({"kind": "table.create", "pid": 1, "extra": 1}, "E_INVALID_REQUEST"),
        ({"kind": "advance", "pid": 1, "fd": 0, "bytes": 1.5}, "E_INVALID_REQUEST"),
        ({"kind": "table.clone", "parentPid": 9, "childPid": 9}, "E_TABLE_UNKNOWN"),
    ]
    for idx, (op, err) in enumerate(invalid_cases):
        suite.add(
            f"test_invalid_request_and_semantic_failures_are_atomic/{idx}",
            _wrap(
                lambda o=op, e=err: (
                    test_invalid_request_and_semantic_failures_are_atomic(o, e)
                )
            ),
        )

    config_cases: list[dict[str, object] | None] = [
        None,
        {"maxTables": 0, "maxDescriptorsPerTable": 1, "maxOpenDescriptions": 1},
        {"maxTables": 1, "maxDescriptorsPerTable": 1.0, "maxOpenDescriptions": 1},
        {"maxTables": 1, "maxDescriptorsPerTable": 1, "maxOpenDescriptions": 65},
    ]
    for idx, cfg in enumerate(config_cases):
        suite.add(
            f"test_constructor_checks_exact_config_shape_and_range/{idx}",
            _wrap(
                lambda c=cfg: test_constructor_checks_exact_config_shape_and_range(c)
            ),
        )

    malformed_cases: list[Callable[[dict[str, Any]], None]] = [
        lambda state: state.update(version=True),
        lambda state: state.update(config={"maxTables": 1}),
        lambda state: state.update(nextDescriptionId=0),
        lambda state: state.update(tables={}),
        lambda state: state.update(descriptions=[{"bad": 1}]),
        lambda state: state.update(history={}),
    ]
    for idx, mut in enumerate(malformed_cases):
        suite.add(
            f"test_restore_rejects_malformed_envelopes/{idx}",
            _wrap(lambda m=mut: test_restore_rejects_malformed_envelopes(m)),
        )

    noncanon_cases: list[Callable[[dict[str, Any]], None]] = [
        lambda state: state.update(debug=True),
        lambda state: state.update(nextDescriptionId=2),
        lambda state: state["tables"].append({"pid": 4, "bindings": []}),
        lambda state: state["history"].append({"kind": "unknown"}),
    ]
    for idx, mut in enumerate(noncanon_cases):
        suite.add(
            f"test_restore_rejects_noncanonical_or_impossible_snapshots/{idx}",
            _wrap(
                lambda m=mut: (
                    test_restore_rejects_noncanonical_or_impossible_snapshots(m)
                )
            ),
        )

    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
