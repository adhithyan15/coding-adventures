"""Select existing Forme host setup for each platform build worker.

The registry gate chooses tests from impact before build-only prerequisites are
added. This selector checks the exact closure that the current worker will
execute, so a prerequisite Forme package gets its required host setup.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Any

LINUX_CGROUP_PACKAGES = frozenset(
    {
        "typescript/forme-sandbox-core",
        "typescript/forme-sandbox-linux",
    }
)
WINDOWS_MSVC_PACKAGES = frozenset({"typescript/forme-sandbox-windows"})


class PlanSelectionError(ValueError):
    """The persisted build plan cannot prove this worker's package closure."""


def _package_names(value: Any, label: str) -> set[str]:
    if not isinstance(value, list) or any(not isinstance(item, str) for item in value):
        raise PlanSelectionError(f"{label} must be an array of package names")
    return set(value)


def _all_package_names(plan: dict[str, Any]) -> set[str]:
    packages = plan.get("packages")
    if not isinstance(packages, list) or any(
        not isinstance(package, dict) or not isinstance(package.get("name"), str)
        for package in packages
    ):
        raise PlanSelectionError("build plan packages must list package names")
    return {package["name"] for package in packages}


def _shard_packages(plan: dict[str, Any], key: str, shard_index: int) -> set[str]:
    shards = plan.get(key)
    if not isinstance(shards, list) or not shards:
        raise PlanSelectionError(f"build plan is missing non-empty {key}")
    matches = [
        shard
        for shard in shards
        if isinstance(shard, dict) and type(shard.get("index")) is int
        and shard["index"] == shard_index
    ]
    if len(matches) != 1:
        raise PlanSelectionError(f"{key} must contain exactly one index {shard_index}")
    return _package_names(
        matches[0].get("package_names"), f"{key}[{shard_index}].package_names"
    )


def worker_packages(
    plan: dict[str, Any], *, platform: str, shard_index: int,
    pr_shard: bool, full_shard: bool,
) -> set[str]:
    """Return the package closure actually executed by this platform worker."""
    if platform not in {"linux", "windows"}:
        raise PlanSelectionError("platform must be linux or windows")
    if pr_shard and full_shard:
        raise PlanSelectionError(
            "a worker cannot be both a PR shard and a full-build shard"
        )
    if pr_shard:
        marker = (
            "pr_sharding_selected" if platform == "linux"
            else "windows_pr_sharding_selected"
        )
        shard_key = "pr_shards" if platform == "linux" else "windows_pr_shards"
        if type(plan.get(marker)) is not bool or not plan[marker]:
            raise PlanSelectionError(f"{marker} is missing or false in build plan")
        if shard_index < 0:
            raise PlanSelectionError("PR shard index must be nonnegative")
        return _shard_packages(plan, shard_key, shard_index)
    if full_shard:
        if shard_index < 0:
            raise PlanSelectionError("full-build shard index must be nonnegative")
        return _shard_packages(plan, "shards", shard_index)
    if shard_index != -1:
        raise PlanSelectionError("an unsharded worker must use shard index -1")
    marker = (
        "pr_sharding_selected" if platform == "linux"
        else "windows_pr_sharding_selected"
    )
    if plan.get(marker) is True:
        raise PlanSelectionError(
            f"plan selected {platform} PR shards but worker is unsharded"
        )
    overrides = plan.get("platform_overrides")
    if "platform_overrides" in plan and not isinstance(overrides, dict):
        raise PlanSelectionError("platform_overrides must be an object")
    if isinstance(overrides, dict) and platform in overrides:
        platform_override = overrides[platform]
        if not isinstance(platform_override, dict):
            raise PlanSelectionError(f"platform_overrides.{platform} must be an object")
        if "affected_packages" not in platform_override:
            raise PlanSelectionError(
                f"platform_overrides.{platform}.affected_packages is required"
            )
        affected = platform_override["affected_packages"]
        label = f"platform_overrides.{platform}.affected_packages"
    elif "affected_packages" in plan:
        affected = plan["affected_packages"]
        label = "affected_packages"
    else:
        raise PlanSelectionError("build plan is missing affected_packages")
    if affected is None:
        return _all_package_names(plan)
    return _package_names(affected, label)


def required_setups(
    plan: dict[str, Any], *, platform: str, shard_index: int,
    pr_shard: bool, full_shard: bool,
) -> dict[str, bool]:
    """Select setup from this worker closure without broadening a test gate."""
    packages = worker_packages(
        plan, platform=platform, shard_index=shard_index,
        pr_shard=pr_shard, full_shard=full_shard,
    )
    return {
        "linux_cgroup_required": bool(packages & LINUX_CGROUP_PACKAGES),
        "windows_msvc_required": bool(packages & WINDOWS_MSVC_PACKAGES),
    }


def _bool_arg(value: str) -> bool:
    if value not in {"true", "false"}:
        raise argparse.ArgumentTypeError("expected true or false")
    return value == "true"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("plan", type=Path)
    parser.add_argument("--platform", choices=("linux", "windows"), required=True)
    parser.add_argument("--shard-index", type=int, required=True)
    parser.add_argument("--pr-shard", type=_bool_arg, required=True)
    parser.add_argument("--full-shard", type=_bool_arg, required=True)
    args = parser.parse_args()
    try:
        plan = json.loads(args.plan.read_text(encoding="utf-8"))
        if not isinstance(plan, dict):
            raise PlanSelectionError("build plan must be a JSON object")
        required = required_setups(
            plan,
            platform=args.platform,
            shard_index=args.shard_index,
            pr_shard=args.pr_shard,
            full_shard=args.full_shard,
        )
    except (OSError, json.JSONDecodeError, PlanSelectionError) as error:
        parser.exit(2, f"forme cgroup selection failed: {error}\n")
    for key, value in required.items():
        print(f"{key}={str(value).lower()}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
