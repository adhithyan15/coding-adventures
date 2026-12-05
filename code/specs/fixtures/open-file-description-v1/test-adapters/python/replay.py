#!/usr/bin/env python3
"""External HOS04b fixture reader; the reusable package never reads files."""

from __future__ import annotations

import hashlib
import json
from decimal import Decimal
from pathlib import Path
from typing import Any

from open_file_description import OpenFileDescriptionError, OpenFileDescriptionTable

EXPECTED_SHA256 = "1e8492d9d3ed374d4d29b70b03f30ee40bc02d618f0381e098fd336d015126cb"
MAX_SAFE_INTEGER = 9_007_199_254_740_991
FIXTURE = Path(__file__).resolve().parents[2] / "descriptors.json"


def reject_constant(token: str) -> None:
    raise ValueError(f"non-finite JSON number: {token}")


def exact_values(value: Any) -> Any:
    """Convert only mathematically integral safe Decimal values to int."""
    if isinstance(value, Decimal):
        if (
            value.is_finite()
            and value == value.to_integral_value()
            and abs(value) <= MAX_SAFE_INTEGER
        ):
            return int(value)
        return value
    if isinstance(value, list):
        return [exact_values(item) for item in value]
    if isinstance(value, dict):
        return {key: exact_values(item) for key, item in value.items()}
    return value


def strict_equal(left: Any, right: Any) -> bool:
    if type(left) is not type(right):
        return False
    if type(left) is dict:
        return left.keys() == right.keys() and all(
            strict_equal(left[k], right[k]) for k in left
        )
    if type(left) is list:
        return len(left) == len(right) and all(
            strict_equal(a, b) for a, b in zip(left, right, strict=True)
        )
    return left == right


def load_fixture() -> dict[str, Any]:
    raw = FIXTURE.read_bytes()
    actual = hashlib.sha256(raw).hexdigest()
    if actual != EXPECTED_SHA256:
        raise AssertionError(f"fixture digest changed: {actual}")
    parsed = json.loads(
        raw,
        parse_int=Decimal,
        parse_float=Decimal,
        parse_constant=reject_constant,
    )
    return exact_values(parsed)


def assert_unchanged(table: OpenFileDescriptionTable, request: Any) -> dict[str, Any]:
    before = table.snapshot()
    result = table.apply(request)
    if result.get("unchanged") is True and not strict_equal(table.snapshot(), before):
        raise AssertionError("rejected request changed state")
    return result


def main() -> None:
    fixture = load_fixture()
    if (
        fixture.get("schemaVersion") != 1
        or fixture.get("profile") != "open-file-description-v1"
    ):
        raise AssertionError("unexpected fixture envelope")

    for token in ("1", "1.0", "1e0"):
        if exact_values(Decimal(token)) != 1:
            raise AssertionError(f"integral JSON token {token} was not normalized")
    rounded_fraction = exact_values(Decimal("9007199254740991.1"))
    if not isinstance(rounded_fraction, Decimal):
        raise AssertionError("fractional safe-integer edge was rounded into an integer")
    token_table = OpenFileDescriptionTable(
        {"maxTables": 1, "maxDescriptorsPerTable": 1, "maxOpenDescriptions": 1}
    )
    if token_table.apply({"kind": "table.create", "pid": rounded_fraction}) != {
        "error": "E_INVALID_REQUEST",
        "unchanged": True,
    }:
        raise AssertionError("fractional integer field was accepted")

    for item in fixture["invalidConfigs"]:
        try:
            OpenFileDescriptionTable(item["config"])
        except OpenFileDescriptionError as error:
            if error.code != item["error"]:
                raise AssertionError(f"{item['id']}: {error.code}") from error
        else:
            raise AssertionError(f"{item['id']}: invalid config accepted")

    for item in fixture["invalidSnapshots"]:
        try:
            OpenFileDescriptionTable.restore(item["snapshot"])
        except OpenFileDescriptionError as error:
            if error.code != item["error"]:
                raise AssertionError(f"{item['id']}: {error.code}") from error
        else:
            raise AssertionError(f"{item['id']}: invalid snapshot accepted")

    transitions = 0
    restores = 0
    for case in fixture["cases"]:
        table = OpenFileDescriptionTable(case["config"])
        checkpoints: dict[int, dict[str, Any]] = {}
        for index, (request, expected) in enumerate(
            zip(case["operations"], case["expected"], strict=True), start=1
        ):
            actual = assert_unchanged(table, request)
            if not strict_equal(actual, expected):
                raise AssertionError(
                    f"{case['id']} op {index}: {actual!r} != {expected!r}"
                )
            transitions += 1
            if index in case["restoreAfter"]:
                checkpoints[index] = table.snapshot()

        if not strict_equal(table.snapshot(), case["finalSnapshot"]):
            raise AssertionError(f"{case['id']}: final snapshot differs")

        for index, checkpoint in checkpoints.items():
            restored = OpenFileDescriptionTable.restore(checkpoint)
            for suffix_index in range(index, len(case["operations"])):
                request = case["operations"][suffix_index]
                expected = case["expected"][suffix_index]
                actual = assert_unchanged(restored, request)
                if not strict_equal(actual, expected):
                    raise AssertionError(
                        f"{case['id']} restore {index} op {suffix_index + 1}: mismatch"
                    )
            if not strict_equal(restored.snapshot(), case["finalSnapshot"]):
                raise AssertionError(f"{case['id']} restore {index}: final mismatch")
            restores += 1

    print(
        f"HOS04b Python replay passed: {len(fixture['cases'])} cases, "
        f"{transitions} operations, {len(fixture['invalidConfigs'])} invalid configs, "
        f"{len(fixture['invalidSnapshots'])} invalid snapshots, {restores} restores"
    )


if __name__ == "__main__":
    main()
