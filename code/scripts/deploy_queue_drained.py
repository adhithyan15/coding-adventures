#!/usr/bin/env python3
"""Has the old ``gh-pages-deployment`` queue drained?  Read-only.

Why this exists
===============

The split deploy workflows are moving from one shared concurrency group to one
group per app.  A run that is still waiting in the old group builds the commit
it was started for.  If a newer run published first, through the new groups,
that old run would later put a stale site back over it.  So the change must
not land while any old run is outstanding::

    old group:   [ old run of code39 ........ waiting ]----> publishes (stale!)
    new group:        [ newer run of code39 ]-> publishes
                                                       ^ overwritten

What it asks
============

The API cannot list the members of a concurrency group, so this asks, for every
workflow file here that names a gh-pages group, how many of its runs are in
each unfinished state.  Runs of files that no longer exist are not seen.

Exit status: 0 drained, 1 runs outstanding, 2 cannot tell.  A query that fails
or answers oddly is "cannot tell", never "drained".

``gh`` is reached through an injected function (``get``), so the tests use a
fake and only :func:`main` starts a process.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from collections.abc import Callable, Mapping
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
GROUPS = ("gh-pages-deployment", "gh-pages-publish")
# Every state from which a run may still go on to publish.
UNFINISHED = ("requested", "waiting", "pending", "queued", "in_progress")
# An owner, then a name that is not only dots: nothing that can climb a path.
REPOSITORY = re.compile(r"[A-Za-z0-9-]+/(?!\.+$)[A-Za-z0-9_.-]+")

#: Performs one GitHub API GET and returns the decoded JSON.
Get = Callable[[str], object]


class CannotTell(Exception):
    """The answer is unknown, which must not be read as drained."""


def writers(workflows: Mapping[str, str]) -> list[str]:
    """The workflow file names that mention a gh-pages group."""
    return sorted(
        name for name, text in workflows.items()
        if any(group in text for group in GROUPS)
    )


def outstanding(get: Get, repository: str, files: list[str]) -> list[tuple]:
    """``(file, status, count)`` for every unfinished run of ``files``."""
    if not REPOSITORY.fullmatch(repository):
        raise CannotTell(f"not an owner/name repository: {repository!r}")
    if not files:
        raise CannotTell("no gh-pages workflow was found to ask about")
    found = []
    for name in files:
        for status in UNFINISHED:
            path = (f"repos/{repository}/actions/workflows/{name}/runs"
                    f"?status={status}&per_page=1")
            answer = get(path)
            count = answer.get("total_count") if isinstance(answer, dict) else None
            if type(count) is not int or count < 0:
                raise CannotTell(f"{name} ({status}): no total_count in the answer")
            if count:
                found.append((name, status, count))
    return found


def gh_get(path: str) -> object:
    """The real client: ``gh api``, which only reads with ``--method GET``."""
    try:
        done = subprocess.run(
            ["gh", "api", "--method", "GET", path],
            capture_output=True, text=True, timeout=60, check=True,
        )
        return json.loads(done.stdout)
    except (OSError, subprocess.SubprocessError, ValueError) as error:
        raise CannotTell(f"`gh api {path}` failed: {type(error).__name__}") from error


def main(argv: list[str] | None = None, get: Get = gh_get, root: Path = ROOT) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("repository", help="owner/name")
    arguments = parser.parse_args(argv)
    workflows = {
        path.name: path.read_text(encoding="utf-8")
        for path in (root / ".github" / "workflows").glob("*.y*ml")
    }
    try:
        found = outstanding(get, arguments.repository, writers(workflows))
    except CannotTell as problem:
        print(f"cannot tell: {problem}", file=sys.stderr)
        return 2
    if not found:
        print("drained: no unfinished gh-pages deploy runs")
        return 0
    for name, status, count in found:
        print(f"{name}: {count} {status}")
    print(f"not drained: {sum(c for _, _, c in found)} run(s) outstanding")
    return 1


if __name__ == "__main__":
    sys.exit(main())
