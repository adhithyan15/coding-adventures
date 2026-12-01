"""Replay the shared HOS04d vectors against the native Python package."""

from __future__ import annotations

import json
import sys
from decimal import Decimal
from pathlib import Path

CODE_DIR = Path(__file__).resolve().parents[2].parents[2]
FIXTURE = Path(__file__).resolve().parents[2] / "timers.json"
PACKAGE_SOURCE = CODE_DIR / "packages" / "python" / "virtual-deadline-queue" / "src"
sys.path.insert(0, str(PACKAGE_SOURCE))

from virtual_deadline_queue import QueueError, TimerQueue  # noqa: E402


def _unique_object(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key: {key}")
        result[key] = value
    return result


def _reject_constant(token: str) -> None:
    raise ValueError(f"non-standard JSON number: {token}")


def _same(left: object, right: object) -> bool:
    """Compare JSON values without Python's bool-is-an-int equivalence."""
    if type(left) is dict and type(right) is dict:
        return left.keys() == right.keys() and all(
            _same(left[key], right[key]) for key in left
        )
    if type(left) is list and type(right) is list:
        return len(left) == len(right) and all(
            _same(a, b) for a, b in zip(left, right, strict=True)
        )
    if type(left) is bool or type(right) is bool:
        return type(left) is bool and type(right) is bool and left is right
    if type(left) in (int, float, Decimal) and type(right) in (int, float, Decimal):
        return float(left) == float(right)
    return type(left) is type(right) and left == right


def _expect(actual: object, expected: object, context: str) -> None:
    if not _same(actual, expected):
        raise AssertionError(f"{context}: expected {expected!r}, got {actual!r}")


def main() -> int:
    with FIXTURE.open("r", encoding="utf-8") as fixture_file:
        fixture = json.load(
            fixture_file,
            parse_int=Decimal,
            parse_float=Decimal,
            parse_constant=_reject_constant,
            object_pairs_hook=_unique_object,
        )
    if (
        fixture["schemaVersion"] != 1
        or fixture["profile"] != "virtual-deadline-queue-v2"
    ):
        raise AssertionError("unexpected HOS04d fixture identity")

    for invalid in fixture["invalidCapacities"]:
        try:
            TimerQueue(invalid["value"])
        except QueueError as error:
            _expect(
                error.code,
                invalid["error"],
                invalid.get("id", "capacity"),
            )
        else:
            raise AssertionError(
                f"capacity unexpectedly accepted: {invalid['value']!r}"
            )

    for invalid in fixture["invalidSnapshots"]:
        try:
            TimerQueue.restore(invalid["snapshot"])
        except QueueError as error:
            _expect(error.code, invalid["error"], invalid["id"])
        else:
            raise AssertionError(f"snapshot unexpectedly accepted: {invalid['id']}")

    total_operations = 0
    restore_replays = 0
    for case in fixture["cases"]:
        operations = case["operations"]
        expected = case["expected"]
        if len(operations) != len(expected):
            raise AssertionError(f"{case['id']}: operation and expected counts differ")
        queue = TimerQueue(case["capacity"])
        outcomes = []
        snapshots = []
        for index, (operation, wanted) in enumerate(
            zip(operations, expected, strict=True)
        ):
            before = queue.snapshot()
            actual = queue.apply(operation)
            _expect(actual, wanted, f"{case['id']} operation {index}")
            if "error" in wanted:
                _expect(queue.snapshot(), before, f"{case['id']} atomic error {index}")
            outcomes.append(actual)
            snapshots.append(queue.snapshot())
        _expect(queue.snapshot(), case["finalSnapshot"], f"{case['id']} final snapshot")

        for prefix in case["restoreAfter"]:
            prefix = int(prefix)
            wire_snapshot = json.loads(
                json.dumps(snapshots[prefix - 1], allow_nan=False),
                parse_int=Decimal,
                parse_float=Decimal,
                parse_constant=_reject_constant,
                object_pairs_hook=_unique_object,
            )
            restored = TimerQueue.restore(wire_snapshot)
            for index in range(prefix, len(operations)):
                actual = restored.apply(operations[index])
                _expect(
                    actual, outcomes[index], f"{case['id']} restored suffix {index}"
                )
            _expect(
                restored.snapshot(),
                case["finalSnapshot"],
                f"{case['id']} restored final snapshot at {prefix}",
            )
            restore_replays += len(operations) - prefix
        total_operations += len(operations)

    print(
        f"HOS04d v2: {len(fixture['cases'])} cases, {total_operations} operations, "
        f"{restore_replays} restored-suffix operations, "
        f"{len(fixture['invalidCapacities'])} invalid capacities, "
        f"{len(fixture['invalidSnapshots'])} invalid snapshots passed"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
