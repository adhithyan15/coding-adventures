#!/usr/bin/env python3
"""Derive the Mosaic Swift runtime conformance flag from a build plan."""

from __future__ import annotations

import argparse
import json
import subprocess
from pathlib import Path
from typing import Any


ACCEPTANCE_PACKAGES = frozenset(
    {
        "rust/mosaic-app-bindings",
        "rust/mosaic-app-capi",
        "rust/mosaic-app-conformance",
        "rust/mosaic-app-runtime",
        "rust/task-mosaic-app",
        # This lane has built and launched Engram since #13728 without Engram
        # being able to trigger it: a change to `host/swiftui/EngramEffects.swift`
        # affects only `mosaic/programs/engram-app`, which was not listed, so the
        # one check that compiles that handler was skipped for exactly the edits
        # most likely to break it. Both entries added with the Compose migration.
        "rust/engram-mosaic-app",
        # Journal (J5b) is emitted and compiled by this lane.
        "rust/journal-core",
        "rust/journal-mosaic-app",
        "rust/mosaic-compile",
        "rust/mosaic-emit-swiftui",
        "rust/mosaic-ios-project",
        "rust/mosaic-package-artifact-builder",
        "rust/moslayout-compiler",
        "rust/mosmodel-compiler",
        "rust/mosstyle-compiler",
        "mosaic/programs/task-app",
        "mosaic/programs/engram-app",
        "mosaic/programs/journal-app",
    }
)
ACCEPTANCE_PACKAGE_PREFIXES = ("mosaic/mosaic-pkg-",)
CI_WORKFLOW_PATH = ".github/workflows/ci.yml"
# The lane's own shell scripts (UI89 §2.4): they belong to no package, so a
# change to one reaches the lane only through this list.
CI_SCRIPT_PATHS = (
    # Run on macOS `/bin/bash` 3.2 to guard the timing syntax used by this lane.
    "code/scripts/tests/kiln_timing_shell_contract.sh",
    # Builds and checks each app through Flutter for phones (UI89 §7).
    "code/scripts/build-mosaic-flutter-phone-app.sh",
    "code/scripts/build-mosaic-xcframework.sh",
    "code/scripts/build-mosaic-ios-dylibs.sh",
    "code/scripts/mosaic-ios-simulator-gate.sh",
)


def requires_mosaic_swift_runtime(
    plan: dict[str, Any], *, workflow_changed: bool = False
) -> bool:
    """Return whether this plan must exercise the generated Swift binding."""

    if workflow_changed:
        return True
    affected = plan.get("affected_packages")
    if affected is None:
        return True
    if not isinstance(affected, list):
        raise ValueError("affected_packages must be an array or null")
    return any(
        package in ACCEPTANCE_PACKAGES
        or package.startswith(ACCEPTANCE_PACKAGE_PREFIXES)
        for package in affected
    )


def workflow_changed(repo_root: Path, diff_base: str) -> bool:
    """Return whether the main CI workflow, or a script only this lane runs,
    differs from the selected base."""

    result = subprocess.run(
        [
            "git",
            "diff",
            "--quiet",
            f"{diff_base}...HEAD",
            "--",
            CI_WORKFLOW_PATH,
            *CI_SCRIPT_PATHS,
        ],
        cwd=repo_root,
        check=False,
    )
    if result.returncode not in (0, 1):
        raise RuntimeError(f"git diff exited with status {result.returncode}")
    return result.returncode == 1


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("plan", type=Path)
    parser.add_argument("--repo-root", type=Path)
    parser.add_argument("--diff-base")
    args = parser.parse_args()

    if (args.repo_root is None) != (args.diff_base is None):
        parser.error("--repo-root and --diff-base must be provided together")

    with args.plan.open(encoding="utf-8") as handle:
        plan = json.load(handle)
    if not isinstance(plan, dict):
        raise ValueError("build plan root must be an object")

    changed = False
    if args.repo_root is not None and args.diff_base is not None:
        changed = workflow_changed(args.repo_root, args.diff_base)

    required = requires_mosaic_swift_runtime(plan, workflow_changed=changed)
    print(f"required={'true' if required else 'false'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
