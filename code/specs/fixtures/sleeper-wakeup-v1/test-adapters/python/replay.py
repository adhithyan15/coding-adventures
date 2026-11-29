"""Replay the shared sleeper profile vectors against the native reducers."""

from __future__ import annotations

import hashlib
import json
from decimal import Decimal
from pathlib import Path
from typing import Any

from sleeper_wakeup_profile import SleeperWakeupError, SleeperWakeupProfile

EXPECTED_SHA256 = "339d8e33384b62349e732ad21390fc2e97b99867aac2fa6b9363f047bd903086"


def same_json(actual: Any, expected: Any, path: str = "$") -> None:
    """Compare JSON values recursively without Python bool/int conflation."""
    if type(actual) is dict and type(expected) is dict:
        if actual.keys() != expected.keys():
            raise AssertionError(f"{path}: keys differ")
        for key in expected:
            same_json(actual[key], expected[key], f"{path}.{key}")
        return
    if type(actual) is list and type(expected) is list:
        if len(actual) != len(expected):
            raise AssertionError(f"{path}: array lengths differ")
        for index, (actual_item, expected_item) in enumerate(
            zip(actual, expected, strict=True)
        ):
            same_json(actual_item, expected_item, f"{path}[{index}]")
        return
    if type(actual) is bool or type(expected) is bool:
        equal = type(actual) is bool and type(expected) is bool and actual == expected
    elif type(actual) in (int, float, Decimal) and type(expected) in (
        int,
        float,
        Decimal,
    ):
        equal = actual == expected
    else:
        equal = type(actual) is type(expected) and actual == expected
    if not equal:
        raise AssertionError(f"{path}: {actual!r} != {expected!r}")


def run() -> None:
    fixture_dir = Path(__file__).resolve().parents[2]
    fixture_path = fixture_dir / "cases.json"
    raw = fixture_path.read_bytes()
    digest = hashlib.sha256(raw).hexdigest()
    if digest != EXPECTED_SHA256:
        raise AssertionError(f"fixture digest changed: {digest}")
    fixture = json.loads(
        raw,
        parse_float=Decimal,
        parse_constant=lambda value: (_ for _ in ()).throw(ValueError(value)),
    )
    if fixture["schemaVersion"] != 1 or len(fixture["cases"]) != 4:
        raise AssertionError("fixture version/case count changed")

    total_steps = 0
    for case in fixture["cases"]:
        operations = case["operations"]
        expected_steps = case["expectedSteps"]
        if len(operations) != len(expected_steps):
            raise AssertionError(
                f"{case['id']}: operation and expectation counts differ"
            )
        profile = SleeperWakeupProfile(
            case["initial"]["processTable"], case["initial"]["timerQueue"]
        )
        results: list[dict[str, Any]] = []
        snapshots: list[dict[str, Any]] = []
        for index, (operation, expected) in enumerate(
            zip(operations, expected_steps, strict=True), start=1
        ):
            result = profile.apply(operation)
            if expected["error"] is None:
                same_json(
                    result,
                    {"ok": {"effects": expected["effects"]}},
                    f"{case['id']} step {index} result",
                )
            else:
                same_json(
                    result,
                    {"error": expected["error"], "unchanged": True},
                    f"{case['id']} step {index} error",
                )
            state = profile.snapshot()
            same_json(
                state, expected["snapshot"], f"{case['id']} step {index} snapshot"
            )
            results.append(result)
            snapshots.append(state)
        for prefix in case["restoreAfter"]:
            restored = SleeperWakeupProfile.from_snapshot(snapshots[prefix - 1])
            same_json(
                restored.snapshot(),
                snapshots[prefix - 1],
                f"{case['id']} restore {prefix}",
            )
            for index in range(prefix, len(operations)):
                result = restored.apply(operations[index])
                same_json(
                    result,
                    results[index],
                    f"{case['id']} restore {prefix} suffix {index + 1} result",
                )
                same_json(
                    restored.snapshot(),
                    snapshots[index],
                    f"{case['id']} restore {prefix} suffix {index + 1} snapshot",
                )
        total_steps += len(operations)

    for invalid in fixture["invalidSnapshots"]:
        try:
            SleeperWakeupProfile.from_snapshot(invalid["profileSnapshot"])
        except SleeperWakeupError as error:
            if error.code != invalid["error"]:
                raise AssertionError(f"{invalid['id']}: {error.code}") from error
        else:
            raise AssertionError(f"{invalid['id']}: invalid snapshot was accepted")

    case_count = len(fixture["cases"])
    invalid_count = len(fixture["invalidSnapshots"])
    print(
        f"HOS04e fixture replay passed: {case_count} cases, "
        f"{total_steps} transitions, {invalid_count} invalid snapshots"
    )


if __name__ == "__main__":
    run()
