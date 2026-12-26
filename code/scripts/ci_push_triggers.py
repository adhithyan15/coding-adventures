#!/usr/bin/env python3
"""Keep "pushing a branch costs no CI" true (spec CI-S21).

The warehouse pattern backs work up by pushing branches without opening a pull
request. That is free only while no workflow runs on such a push. This check
reads every workflow and fails when one would.

    on: push                                  -> fails (every branch)
    on: {push: {paths: [a]}}                  -> fails (no branch filter)
    on: {push: {branches: [main, "dev/*"]}}   -> fails (matches dev/x)
    on: {push: {branches-ignore: [main]}}     -> fails (everything else)
    on: create                                -> fails (a new branch)
    on: {push: {branches: [main]}}            -> passes
    on: {push: {tags: ["v*"]}}                -> passes (tags only)

One YAML trap: a bare `on:` key is YAML 1.1 for the boolean true, so a loaded
workflow usually has the key `True`, not `"on"`. Both are read.

Anything the check cannot read is a failure, never a pass.

The decision is a pure function of the loaded documents. `main` receives the
workflow reader and the printer; only the block at the bottom touches the host
(it reads `.github/workflows/*.yml` and `*.yaml`, and writes stdout). PyYAML is
the one third-party need, as for check_release_workflow_actions.py.
"""

from __future__ import annotations

import sys
from collections.abc import Callable, Mapping
from pathlib import Path

import yaml

ALLOWED_BRANCH = "main"


def _push_problem(push: object) -> str | None:
    """Why this `push:` value can match a branch other than main, or None."""
    if push is None:
        return "push has no branch filter"
    if not isinstance(push, Mapping):
        return "push is not a mapping"
    if "branches-ignore" in push:
        return "push uses branches-ignore"
    if "branches" not in push:
        # With only a tag filter, GitHub does not run the workflow for branches.
        if "tags" in push or "tags-ignore" in push:
            return None
        return "push has no branch filter"
    branches = push["branches"]
    if isinstance(branches, str):
        branches = [branches]
    if not isinstance(branches, list) or not branches:
        return "push branches is not a non-empty list"
    # A "!pattern" entry only narrows the match, so it is harmless.
    others = [
        str(b) for b in branches if b != ALLOWED_BRANCH and not str(b).startswith("!")
    ]
    return f"push matches {', '.join(others)}" if others else None


def problems(document: object) -> list[str]:
    """Every way one loaded workflow would run on a plain branch push."""
    if not isinstance(document, Mapping):
        return ["not a workflow mapping"]
    triggers = document.get("on", document.get(True))
    if isinstance(triggers, str):
        triggers = {triggers: None}
    elif isinstance(triggers, list):
        triggers = dict.fromkeys(str(t) for t in triggers)
    if not isinstance(triggers, Mapping) or not triggers:
        return ["no readable `on:` section"]
    found = []
    if "create" in triggers:
        found.append("create runs when a branch is first pushed")
    if "push" in triggers:
        reason = _push_problem(triggers["push"])
        if reason:
            found.append(reason)
    return found


def check(workflows: Mapping[str, str]) -> list[str]:
    """`workflows` maps a file name to its text; returns "name: reason" lines."""
    if not workflows:
        return ["no workflow files found"]
    found = []
    for name, text in sorted(workflows.items()):
        try:
            reasons = problems(yaml.safe_load(text))
        except yaml.YAMLError:
            reasons = ["cannot parse YAML"]
        found += [f"{name}: {reason}" for reason in reasons]
    return found


def read_workflow_files(directory: Path) -> dict[str, str]:
    """Name to text for each `*.yml` / `*.yaml` directly in `directory`."""
    return {
        path.name: path.read_text(encoding="utf-8")
        for path in directory.iterdir()
        if path.suffix in (".yml", ".yaml")
    }


def main(
    *,
    read_workflows: Callable[[], Mapping[str, str]],
    out: Callable[[str], None],
) -> int:
    try:
        workflows = read_workflows()
    except (OSError, UnicodeError) as error:
        out(f"ci-push-triggers: cannot read workflows: {type(error).__name__}")
        return 1
    found = check(workflows)
    for line in found:
        out(f"ci-push-triggers: {line}")
    if found:
        out("A branch push must start no CI (code/specs/CI-S21-warehouse-pattern.md).")
        return 1
    out(f"ci-push-triggers: {len(workflows)} workflows, none runs on a branch push")
    return 0


if __name__ == "__main__":
    directory = Path(__file__).resolve().parents[2] / ".github" / "workflows"
    sys.exit(main(read_workflows=lambda: read_workflow_files(directory), out=print))
