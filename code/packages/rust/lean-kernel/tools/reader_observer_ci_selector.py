"""Select the Linux CI reader-observer tests from a build plan.

The reader observer has two Cargo feature modes. Run both when lean-kernel is
affected, and widen conservatively when a plan says the full build is needed or
is missing. A present but malformed plan is an error: silently skipping would
turn bad planner data into a false green.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any

PACKAGE_NAME = "rust/lean-kernel"
PLAN_SCHEMA_VERSION = 1


class PlanError(ValueError):
    """Raised when a build plan cannot safely select package tests."""


def _object_without_duplicate_keys(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    """Reject duplicate JSON fields instead of letting the last value win."""
    result: dict[str, Any] = {}
    for key, value in pairs:
        if key in result:
            raise PlanError(f"duplicate JSON field {key!r}")
        result[key] = value
    return result


def _reject_non_json_constant(value: str) -> None:
    """Python accepts NaN and infinities by default, but build plans are JSON."""
    raise PlanError(f"non-JSON numeric constant {value!r}")


def should_run_for_plan(plan: Any) -> bool:
    """Return whether a validated version-1 plan selects lean-kernel tests."""
    if not isinstance(plan, dict):
        raise PlanError("plan root must be an object")

    schema_version = plan.get("schema_version")
    if type(schema_version) is not int or schema_version != PLAN_SCHEMA_VERSION:
        raise PlanError(f"schema_version must be {PLAN_SCHEMA_VERSION}")

    force = plan.get("force")
    if type(force) is not bool:
        raise PlanError("force must be a boolean")

    if "affected_packages" not in plan:
        raise PlanError("affected_packages is required")
    affected = plan["affected_packages"]
    if affected is not None and (
        not isinstance(affected, list)
        or any(not isinstance(name, str) for name in affected)
    ):
        raise PlanError("affected_packages must be null or an array of strings")

    return force or affected is None or PACKAGE_NAME in affected


def should_run_for_file(plan_path: Path) -> bool:
    """Treat an absent plan as full-build selection; reject unreadable plans."""
    try:
        with plan_path.open("r", encoding="utf-8") as handle:
            plan = json.load(
                handle,
                object_pairs_hook=_object_without_duplicate_keys,
                parse_constant=_reject_non_json_constant,
            )
    except FileNotFoundError:
        return True
    return should_run_for_plan(plan)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("plan", nargs="?", type=Path, default=Path("build-plan.json"))
    args = parser.parse_args(argv)
    try:
        decision = should_run_for_file(args.plan)
    except (OSError, ValueError) as exc:
        print(f"reader-observer build-plan error: {exc}", file=sys.stderr)
        return 2
    print("true" if decision else "false")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
