#!/usr/bin/env python3
"""Select the .NET SDK needed by the Board VM C# package from a build plan."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any

PACKAGE = "csharp/board-vm-protocol"
RUNNER_GOOS = {"linux", "darwin", "windows"}


def _reject_non_json_constant(value: str) -> None:
    raise ValueError("non-JSON numeric constant")


def requires_csharp_sdk(plan: Any, goos: str) -> bool:
    """Return whether the effective package plan requires SDK 10.

    Validate the selected state before applying `force`: force changes whether
    the package is selected, but it must not make malformed planner data valid.
    """
    if not isinstance(plan, dict):
        raise TypeError("build plan must be an object")
    if goos not in RUNNER_GOOS:
        raise ValueError(f"unsupported runner GOOS: {goos!r}")

    force = plan.get("force", False)
    if not isinstance(force, bool):
        raise TypeError("build plan force must be a boolean when present")

    overrides = plan.get("platform_overrides")
    if "platform_overrides" in plan and not isinstance(overrides, dict):
        raise TypeError("platform_overrides must be an object when present")

    state = plan
    if overrides is not None and goos in overrides:
        state = overrides[goos]
        if not isinstance(state, dict):
            raise TypeError(f"{goos} platform override must be an object")

    if "affected_packages" not in state:
        raise ValueError("selected plan state is missing affected_packages")
    affected = state["affected_packages"]
    if affected is not None and (
        not isinstance(affected, list)
        or any(not isinstance(package, str) for package in affected)
    ):
        raise TypeError("affected_packages must be an array of strings or null")

    return force or affected is None or PACKAGE in affected


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("plan", type=Path)
    parser.add_argument("--goos", required=True, choices=sorted(RUNNER_GOOS))
    args = parser.parse_args()

    try:
        plan = json.loads(
            args.plan.read_text(encoding="utf-8"),
            parse_constant=_reject_non_json_constant,
        )
        required = requires_csharp_sdk(plan, args.goos)
    except (OSError, json.JSONDecodeError, TypeError, ValueError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2

    print(f"required={'true' if required else 'false'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
