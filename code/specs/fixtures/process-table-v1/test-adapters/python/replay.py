#!/usr/bin/env python3
"""Replay the canonical HOS04a records through the native Python reducer.

This is deliberately fixture-side: only this adapter opens repository JSON.
It checks the exact corpus digest, parser number spellings, result/error shape,
every expected snapshot, and each detached restore-and-continue checkpoint.
"""

from __future__ import annotations

import hashlib
import json
import math
from decimal import Decimal, InvalidOperation
from pathlib import Path
from typing import Any

from process_table import MAX_PID, ProcessTable, ProcessTableError

FIXTURE_SHA256 = "532dccf9f9e9e7bbafaef53d2feedd59b8368d6711dc0281f8eb3dbdac2f5b2d"
EXPECTED_CASE_COUNT = 7
EXPECTED_OPERATION_COUNT = 37
EXPECTED_INVALID_CONFIGS = 11
EXPECTED_INVALID_SNAPSHOTS = 12
EXPECTED_LIMIT_RECIPE_COUNT = 99_987
_OBSERVED_NUMBER_TOKENS: set[str] = set()


class FixtureError(AssertionError):
    """The canonical data or its replay differs from the committed contract."""


def _parse_integral_or_float(token: str) -> int | float:
    """Decode exact integral decimal tokens before any binary64 rounding."""
    _OBSERVED_NUMBER_TOKENS.add(token)
    try:
        number = Decimal(token)
    except InvalidOperation as error:
        raise FixtureError(f"invalid JSON number token: {token}") from error
    if (
        number.is_finite()
        and number == number.to_integral_value()
        and abs(number) <= MAX_PID
    ):
        return int(number)
    # Fractional and larger finite values retain ordinary JSON/binary64
    # semantics. Overflow becomes infinity and the process-table boundary
    # rejects it before an operation can commit.
    try:
        return float(token)
    except OverflowError:
        return math.inf if not token.startswith("-") else -math.inf


def _reject_constant(token: str) -> None:
    raise FixtureError(f"non-JSON numeric constant is not allowed: {token}")


def _unique_object(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key, value in pairs:
        if key in result:
            raise FixtureError(f"duplicate JSON object key: {key!r}")
        result[key] = value
    return result


def _load_fixture(path: Path) -> dict[str, Any]:
    raw = path.read_bytes()
    digest = hashlib.sha256(raw).hexdigest()
    if digest != FIXTURE_SHA256:
        raise FixtureError(f"process-table fixture SHA-256 mismatch: {digest}")
    try:
        document = json.loads(
            raw.decode("utf-8"),
            parse_int=_parse_integral_or_float,
            parse_float=_parse_integral_or_float,
            parse_constant=_reject_constant,
            object_pairs_hook=_unique_object,
        )
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise FixtureError(f"cannot parse canonical fixture: {error}") from error
    if type(document) is not dict:
        raise FixtureError("fixture root must be an object")
    required = {
        "schemaVersion",
        "provenance",
        "cases",
        "invalidConfigs",
        "invalidSnapshots",
        "snapshotSeeds",
        "candidateLimitCases",
    }
    if set(document) != required or document["schemaVersion"] != 1:
        raise FixtureError("fixture root has an unexpected shape or version")
    if not {"1.0", "4.0", "8e0", "2.0", "1e0"}.issubset(_OBSERVED_NUMBER_TOKENS):
        raise FixtureError(
            "raw integral decimal/exponent snapshot tokens were not decoded"
        )
    binary64_integer = json.loads(
        "9007199254740993", parse_int=_parse_integral_or_float
    )
    if type(binary64_integer) is not float or binary64_integer != 9007199254740992.0:
        raise FixtureError("general large integer token did not use binary64 semantics")
    return document


def _same_json(actual: object, expected: object, label: str) -> None:
    """Compare JSON recursively while keeping booleans distinct from integers."""
    if type(actual) is not type(expected):
        raise FixtureError(
            f"{label}: type mismatch {type(actual).__name__} != "
            f"{type(expected).__name__}"
        )
    if type(actual) is dict:
        assert type(expected) is dict
        if set(actual) != set(expected):
            raise FixtureError(f"{label}: object keys differ")
        for key in expected:
            _same_json(actual[key], expected[key], f"{label}.{key}")
        return
    if type(actual) is list:
        assert type(expected) is list
        if len(actual) != len(expected):
            raise FixtureError(f"{label}: array lengths differ")
        for index, (actual_item, expected_item) in enumerate(
            zip(actual, expected, strict=True)
        ):
            _same_json(actual_item, expected_item, f"{label}[{index}]")
        return
    if type(actual) is float and actual == 0.0 and expected == 0.0:
        return
    if actual != expected:
        raise FixtureError(f"{label}: {actual!r} != {expected!r}")


def _json_node_count(value: object) -> int:
    """Count JSON value nodes; object keys are strings, not value nodes."""
    if type(value) is dict:
        return 1 + sum(_json_node_count(child) for child in value.values())
    if type(value) is list:
        return 1 + sum(_json_node_count(child) for child in value)
    return 1


def _expand_candidate_limit_recipe(case: dict[str, Any]) -> dict[str, Any]:
    """Expand the one bounded fixture recipe to an ordinary input snapshot."""
    recipe = case["snapshotRecipe"]
    if type(recipe) is not dict or set(recipe) != {
        "kind",
        "count",
        "version",
        "config",
        "nextPid",
        "record",
    }:
        raise FixtureError(f"{case['id']}: snapshot recipe has an invalid shape")
    count = recipe["count"]
    # Validate before allocating. The schema pins this exact count, and the
    # adapter repeats that cap so an edited fixture cannot request huge memory.
    if type(count) is not int or count != EXPECTED_LIMIT_RECIPE_COUNT:
        raise FixtureError(f"{case['id']}: snapshot recipe count is invalid")
    if recipe["kind"] != "exit-result-null-array":
        raise FixtureError(f"{case['id']}: snapshot recipe kind is unsupported")
    if (
        type(recipe["version"]) is not int
        or recipe["version"] != 1
        or type(recipe["nextPid"]) is not int
        or recipe["nextPid"] != 2
    ):
        raise FixtureError(f"{case['id']}: snapshot recipe header changed")
    _same_json(
        recipe["config"],
        {"capacity": 2, "pidLimit": 8},
        f"{case['id']}.recipe.config",
    )
    _same_json(
        recipe["record"],
        {"pid": 1, "parentPid": None, "state": "exited"},
        f"{case['id']}.recipe.record",
    )
    _same_json(
        case["operation"],
        {"kind": "create", "parentPid": 1},
        f"{case['id']}.operation",
    )

    snapshot = {
        "version": recipe["version"],
        "config": dict(recipe["config"]),
        "nextPid": recipe["nextPid"],
        "records": [{**recipe["record"], "exitResult": [None] * count}],
    }
    actual_count = _json_node_count(snapshot)
    candidate_count = actual_count + 5  # one record object and four JSON fields
    if (
        actual_count != case["initialNodeCount"]
        or candidate_count != case["candidateNodeCount"]
        or actual_count != 99_999
        or candidate_count != 100_004
    ):
        raise FixtureError(f"{case['id']}: snapshot recipe node counts changed")
    return snapshot


def _verify_step(
    table: ProcessTable, operation: object, expected: dict[str, Any], label: str
) -> None:
    effect: object = None
    error: str | None = None
    try:
        effect = table.apply(operation)
    except ProcessTableError as caught:
        error = caught.code
    if error != expected["error"]:
        raise FixtureError(f"{label}: error {error!r} != {expected['error']!r}")
    _same_json(effect, expected["effect"], f"{label}.effect")
    _same_json(table.snapshot(), expected["snapshot"], f"{label}.snapshot")


def _verify_restore_points(
    operations: list[object],
    expected_steps: list[dict[str, Any]],
    restore_after: list[int],
    label: str,
) -> None:
    if len(operations) != len(expected_steps):
        raise FixtureError(f"{label}: operation and expected-step counts differ")
    if any(
        type(index) is not int or not 1 <= index <= len(operations)
        for index in restore_after
    ):
        raise FixtureError(
            f"{label}: restore checkpoint is outside the operation sequence"
        )
    if len(set(restore_after)) != len(restore_after):
        raise FixtureError(f"{label}: duplicate restore checkpoints")

    for checkpoint in restore_after:
        checkpoint_snapshot = expected_steps[checkpoint - 1]["snapshot"]
        restored = ProcessTable.from_snapshot(checkpoint_snapshot)
        _same_json(
            restored.snapshot(), checkpoint_snapshot, f"{label}.restore[{checkpoint}]"
        )
        for index in range(checkpoint, len(operations)):
            _verify_step(
                restored,
                operations[index],
                expected_steps[index],
                f"{label}.restored[{checkpoint}].step[{index + 1}]",
            )


def _replay_case(case: dict[str, Any]) -> None:
    if len(case["operations"]) != len(case["expectedSteps"]):
        raise FixtureError(f"{case['id']}: operation and expected-step counts differ")
    config = case["config"]
    table = ProcessTable(config["capacity"], config["pidLimit"])
    for index, (operation, expected) in enumerate(
        zip(case["operations"], case["expectedSteps"], strict=True), start=1
    ):
        _verify_step(table, operation, expected, f"{case['id']}.step[{index}]")
    if case["restoreAfter"]:
        _verify_restore_points(
            case["operations"], case["expectedSteps"], case["restoreAfter"], case["id"]
        )


def _replay_snapshot_seed(seed: dict[str, Any]) -> None:
    table = ProcessTable.from_snapshot(seed["snapshot"])
    _same_json(table.snapshot(), seed["canonicalSnapshot"], f"{seed['id']}.canonical")
    for index, (operation, expected) in enumerate(
        zip(seed["operations"], seed["expectedSteps"], strict=True), start=1
    ):
        _verify_step(table, operation, expected, f"{seed['id']}.step[{index}]")
    if seed["restoreAfter"]:
        _verify_restore_points(
            seed["operations"],
            seed["expectedSteps"],
            seed["restoreAfter"],
            seed["id"],
        )


def replay() -> None:
    fixture_path = Path(__file__).resolve().parents[2] / "processes.json"
    document = _load_fixture(fixture_path)
    cases = document["cases"]
    if len(cases) != EXPECTED_CASE_COUNT:
        raise FixtureError(f"case count {len(cases)} != {EXPECTED_CASE_COUNT}")
    operation_count = 0
    ids: set[str] = set()
    for case in cases:
        case_id = case["id"]
        if case_id in ids:
            raise FixtureError(f"duplicate fixture ID: {case_id}")
        ids.add(case_id)
        operation_count += len(case["operations"])
        _replay_case(case)
    if operation_count != EXPECTED_OPERATION_COUNT:
        raise FixtureError(
            f"operation count {operation_count} != {EXPECTED_OPERATION_COUNT}"
        )

    for invalid in document["invalidConfigs"]:
        try:
            config = invalid["config"]
            ProcessTable(config.get("capacity"), config.get("pidLimit"))
        except ProcessTableError as error:
            if error.code != invalid["error"]:
                raise FixtureError(
                    f"{invalid['id']}: {error.code} != {invalid['error']}"
                ) from error
        else:
            raise FixtureError(
                f"{invalid['id']}: invalid constructor config was accepted"
            )

    if len(document["invalidSnapshots"]) != EXPECTED_INVALID_SNAPSHOTS:
        raise FixtureError(
            "invalid snapshot count changed without updating the adapter"
        )
    for invalid in document["invalidSnapshots"]:
        try:
            ProcessTable.from_snapshot(invalid["snapshot"])
        except ProcessTableError as error:
            if error.code != invalid["error"]:
                raise FixtureError(
                    f"{invalid['id']}: {error.code} != {invalid['error']}"
                ) from error
        else:
            raise FixtureError(f"{invalid['id']}: invalid snapshot was accepted")

    for seed in document["snapshotSeeds"]:
        _replay_snapshot_seed(seed)

    for limit_case in document["candidateLimitCases"]:
        snapshot = _expand_candidate_limit_recipe(limit_case)
        table = ProcessTable.from_snapshot(snapshot)
        before = table.snapshot()
        try:
            table.apply(limit_case["operation"])
        except ProcessTableError as error:
            if error.code != limit_case["error"]:
                raise FixtureError(
                    f"{limit_case['id']}: {error.code} != {limit_case['error']}"
                ) from error
        else:
            raise FixtureError(f"{limit_case['id']}: over-limit candidate was accepted")
        if limit_case["snapshotUnchanged"]:
            _same_json(table.snapshot(), before, f"{limit_case['id']}.atomicSnapshot")

    print(
        "PASS process-table-v1: "
        f"{len(cases)} histories, {operation_count} requests, "
        f"{len(document['invalidConfigs'])} invalid configs, "
        f"{len(document['invalidSnapshots'])} invalid snapshots, "
        f"{len(document['snapshotSeeds'])} numeric snapshot seeds, "
        f"{len(document['candidateLimitCases'])} atomic output-bound case"
    )


if __name__ == "__main__":
    replay()
