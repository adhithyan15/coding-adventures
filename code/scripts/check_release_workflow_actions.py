#!/usr/bin/env python3
"""Fail when a publishing workflow uses a third-party action nobody reviewed.

The risk
========

An action is a program somebody else wrote, run on our runner. In a workflow
that publishes (releases, Pages, package registries), that program sits next to
write tokens and the files users will download. One compromised upstream
repository would put its code into our app.

The rule
========

In every *publishing* workflow, each ``uses:`` must be one of:

* ``actions/*`` or ``github/*`` (GitHub already runs the runner);
* a workflow of this repository (``./.github/workflows/x.yml``), which is then
  checked too;
* a third-party action named in
  ``code/scripts/config/release-third-party-actions.json`` *for that workflow*,
  with a justification, and pinned to a full commit SHA.

The list only shrinks in practice: an entry (or a workflow inside an entry)
that is no longer used fails the check, so removing an action removes its
permission to come back.

A workflow counts as publishing when its file name starts with ``release``,
``deploy`` or ``publish``, when any permission block in it grants a write scope
that can publish, or when some job has no permission block at all (it would get
the repository default, which may be write).
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from collections.abc import Iterator, Mapping
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]
ALLOWLIST = ROOT / "code/scripts/config/release-third-party-actions.json"

FIRST_PARTY_OWNERS = {"actions", "github"}
#: Removed on purpose (replaced by publish_github_release.py); never re-listable.
FORBIDDEN = {"softprops/action-gh-release"}
PUBLISH_SCOPES = {"contents", "packages", "id-token", "pages", "attestations"}
PUBLISH_PREFIXES = ("release", "deploy", "publish")
FULL_SHA = re.compile(r"[0-9a-f]{40}")
LOCAL_WORKFLOW = "./.github/workflows/"


class PolicyError(Exception):
    """A publishing workflow or the allowlist breaks the rule."""


def grants_publishing(permissions: object) -> bool:
    if isinstance(permissions, str):
        return permissions == "write-all"
    return isinstance(permissions, dict) and any(
        permissions.get(scope) == "write" for scope in PUBLISH_SCOPES
    )


def is_publishing(name: str, workflow: dict) -> bool:
    if name.startswith(PUBLISH_PREFIXES):
        return True
    jobs = (workflow.get("jobs") or {}).values()
    blocks = [workflow.get("permissions")] + [job.get("permissions") for job in jobs]
    if any(grants_publishing(block) for block in blocks):
        return True
    return "permissions" not in workflow and any(
        "permissions" not in job for job in jobs
    )


def uses_of(workflow: dict) -> Iterator[str]:
    """Every action or reusable workflow the file invokes."""
    for job in (workflow.get("jobs") or {}).values():
        for holder in [job, *(job.get("steps") or [])]:
            if "uses" in holder:
                yield str(holder["uses"])


def publishing_uses(workflows: Mapping[str, dict]) -> dict[str, list[str]]:
    """``uses:`` values per publishing workflow, following local workflow calls."""
    pending = sorted(n for n, w in workflows.items() if is_publishing(n, w))
    found: dict[str, list[str]] = {}
    while pending:
        name = pending.pop()
        if name in found:
            continue
        if name not in workflows:
            raise PolicyError(f"called workflow does not exist: {name}")
        found[name] = list(uses_of(workflows[name]))
        pending += [
            use.removeprefix(LOCAL_WORKFLOW)
            for use in found[name]
            if use.startswith(LOCAL_WORKFLOW)
        ]
    return found


def read_allowlist(document: object) -> dict[str, set[str]]:
    if not isinstance(document, dict) or document.get("version") != 1:
        raise PolicyError("allowlist must be a version-1 object")
    allowed: dict[str, set[str]] = {}
    for entry in document.get("actions", []):
        action = entry.get("action", "")
        workflows = entry.get("workflows")
        justification = entry.get("justification", "")
        if not action or action != action.lower() or action in allowed:
            raise PolicyError(f"invalid or duplicate allowlist action: {action!r}")
        if action in FORBIDDEN:
            raise PolicyError(f"{action} is forbidden and cannot be allowlisted")
        if not isinstance(justification, str) or not justification.strip():
            raise PolicyError(f"{action}: a justification is required")
        if not isinstance(workflows, list) or not workflows:
            raise PolicyError(f"{action}: list the workflows that may use it")
        allowed[action] = set(workflows)
    return allowed


def check(workflows: Mapping[str, dict], document: object) -> int:
    """Return the number of publishing workflows, or raise with every problem."""
    allowed = read_allowlist(document)
    used: dict[str, set[str]] = {}
    problems = []
    found = publishing_uses(workflows)
    for name, uses in sorted(found.items()):
        for use in uses:
            if use.startswith(LOCAL_WORKFLOW):
                continue
            path, _, ref = use.partition("@")
            parts = path.lower().split("/")
            if use.startswith((".", "docker:")) or len(parts) < 2:
                problems.append(f"{name}: unreviewable action form {use!r}")
                continue
            if parts[0] in FIRST_PARTY_OWNERS:
                continue
            action = "/".join(parts)
            used.setdefault(action, set()).add(name)
            if name not in allowed.get(action, set()):
                problems.append(f"{name}: third-party action not allowed: {action}")
            if FULL_SHA.fullmatch(ref) is None:
                problems.append(f"{name}: {action} must be pinned to a full SHA")
    for action, names in sorted(allowed.items()):
        for name in sorted(names - used.get(action, set())):
            problems.append(f"stale allowlist entry: {action} is not used by {name}")
    if problems:
        raise PolicyError("\n".join(problems))
    return len(found)


def load_workflows(directory: Path) -> dict[str, dict]:
    paths = sorted([*directory.glob("*.yml"), *directory.glob("*.yaml")])
    if not paths:
        raise PolicyError(f"no workflows found in {directory}")
    return {p.name: yaml.safe_load(p.read_text(encoding="utf-8")) for p in paths}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--workflows", type=Path, default=ROOT / ".github/workflows")
    parser.add_argument("--allowlist", type=Path, default=ALLOWLIST)
    args = parser.parse_args(argv)
    try:
        count = check(
            load_workflows(args.workflows),
            json.loads(args.allowlist.read_text(encoding="utf-8")),
        )
    except (PolicyError, OSError, ValueError, AttributeError, yaml.YAMLError) as error:
        print(f"Release workflow action policy failed:\n{error}", file=sys.stderr)
        return 1
    print(f"Release workflow actions: {count} publishing workflows reviewed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
