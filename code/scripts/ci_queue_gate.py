#!/usr/bin/env python3
"""CI queue gauge: "is there room to push?" (spec CI-S21, the warehouse pattern).

CI here runs on a free plan, so finished branches wait locally until the queue
has room. This script answers one question, read-only:

    ghosts_gt24h=2 queued=12 in_progress=8 oldest_queued_age_min=4
    our_branches_queued=3 backpressure=no GATE=open          (one line)

The rules, as a truth table. "idle" means almost nothing is in progress, and
"piling" means the queue is long or its oldest run has waited too long:

    queued < limit | idle | piling | backpressure | GATE
    ---------------+------+--------+--------------+--------
         yes       |  no  |  any   |      no      | open
         yes       | yes  |   no   |      no      | open
         yes       | yes  |  yes   |     YES      | closed
         no        |  no  |  any   |      no      | closed
         no        | yes  |   no   |      no      | closed
         no        | yes  |  yes   |     YES      | closed
      (could not read CI)          |   unknown    | closed

A *ghost* is a run that has been queued for more than 24 hours. It will never
start, so counting it would hold the gate shut for ever. It is left out.

Exit status: 0 open, 1 closed, 2 could not tell (which is also closed).

Structure: the decision is a pure function of what two injected collaborators
report, an `api(path) -> parsed JSON` callable and a `clock() -> epoch seconds`
callable. Only the block at the bottom of this file touches the host (process,
clock, argv, stdout). It is a hand-written bridge: to be generated from Warrant
capability contracts once code/scripts has generated host interfaces. It needs
to run `gh api` (GET) and `git remote get-url origin`, and nothing else.
"""

from __future__ import annotations

import argparse
import json
import re
from collections.abc import Callable, Sequence
from dataclasses import asdict, dataclass
from datetime import datetime

Api = Callable[[str], object]
Clock = Callable[[], float]
Line = Callable[[str], None]

GHOST_AGE_SECONDS = 24 * 60 * 60
PAGE_SIZE = 100
MAX_PAGES = 10  # GitHub serves at most 1000 results of a filtered run listing.

OPEN, CLOSED, UNKNOWN = 0, 1, 2

# Owner and repository names: letters, digits, "-", "_" and ".". The first
# character is not "-" or ".", which also rules out "." and ".." path segments.
_NAME = r"[A-Za-z0-9_][A-Za-z0-9_.-]*"
_REPOSITORY = re.compile(rf"{_NAME}/{_NAME}")


class GateError(Exception):
    """CI could not be read, so the gate must stay closed."""


@dataclass(frozen=True)
class Limits:
    """The thresholds; CI-S21 explains each. Defaults are the production rule."""

    max_queued: int = 50  # open only when fewer than this are queued
    idle_in_progress: int = 1  # "in progress near 0"
    long_queue: int = 20
    stall_minutes: int = 30
    branch_prefix: str = "claude/"


@dataclass(frozen=True)
class Run:
    """The two facts about a workflow run that the verdict needs."""

    age_seconds: float
    branch: str


@dataclass(frozen=True)
class Verdict:
    ghosts_gt24h: int
    queued: int
    in_progress: int
    oldest_queued_age_min: int
    our_branches_queued: int
    backpressure: bool
    gate: str

    def line(self) -> str:
        return (
            f"ghosts_gt24h={self.ghosts_gt24h} queued={self.queued} "
            f"in_progress={self.in_progress} "
            f"oldest_queued_age_min={self.oldest_queued_age_min} "
            f"our_branches_queued={self.our_branches_queued} "
            f"backpressure={'yes' if self.backpressure else 'no'} GATE={self.gate}"
        )


def parse_repository(remote_url: str) -> str:
    """Turn a git remote URL into "owner/name".

    Handles `https://host/owner/name(.git)`, `git@host:owner/name.git` and proxy
    URLs that put the pair last in the path. The result goes into an API path,
    so anything outside the plain name alphabet is refused. The error message
    never repeats the URL, which may carry a credential.
    """
    url = remote_url.strip().rstrip("/").removesuffix(".git")
    match = re.search(rf"[/:]({_NAME}/{_NAME})\Z", url)
    if not match:
        raise GateError("cannot read owner/name from the origin remote; pass --repo")
    return match.group(1)


def _age(run: dict, now: float) -> float:
    """Seconds since the run (or its latest re-run) entered the queue."""
    stamp = run.get("run_started_at") or run["created_at"]
    return now - datetime.fromisoformat(stamp.replace("Z", "+00:00")).timestamp()


def _read_run(run: object, now: float) -> Run:
    """Check one run's shape. GitHub sends a null branch for some runs."""
    if not isinstance(run, dict):
        raise GateError("a run is not an object")
    branch, started = run.get("head_branch"), run.get("run_started_at")
    if not (
        isinstance(run.get("created_at"), str)
        and (branch is None or isinstance(branch, str))
        and (started is None or isinstance(started, str))
    ):
        raise GateError("a run has a field of the wrong type")
    return Run(_age(run, now), branch or "")


def _read_page(body: object, now: float) -> tuple[list[Run], int]:
    """Check one listing page. Anything unexpected must close the gate."""
    if not isinstance(body, dict):
        raise GateError("the listing is not an object")
    total, batch = body.get("total_count"), body.get("workflow_runs")
    if type(total) is not int or total < 0:  # bool is an int, and is refused
        raise GateError("total_count is not a non-negative integer")
    if not isinstance(batch, list):
        raise GateError("workflow_runs is not a list")
    return [_read_run(run, now) for run in batch], total


def list_runs(
    api: Api, repository: str, status: str, now: float
) -> tuple[list[Run], int]:
    """Read every run with `status`, page by page.

    Returns the runs read and GitHub's total. All pages matter: the listing is
    newest first, so ghosts sit at the far end.
    """
    runs: list[Run] = []
    total = 0
    for page in range(1, MAX_PAGES + 1):
        path = (
            f"repos/{repository}/actions/runs"
            f"?status={status}&per_page={PAGE_SIZE}&page={page}"
        )
        try:
            batch, page_total = _read_page(api(path), now)
        except GateError:
            raise
        except Exception as error:  # any surprise at all means "closed"
            raise GateError(f"bad {status} listing: {type(error).__name__}") from error
        runs += batch
        total = max(total, page_total)
        # Only a well-formed short page ends the listing.
        if len(batch) < PAGE_SIZE:
            break
    return runs, total


def evaluate(api: Api, clock: Clock, repository: str, limits: Limits) -> Verdict:
    """Read the queued and in-progress runs and apply the table above."""
    now = clock()

    def split(status: str) -> tuple[list[Run], int, int]:
        runs, total = list_runs(api, repository, status, now)
        live = [r for r in runs if r.age_seconds <= GHOST_AGE_SECONDS]
        ghosts = len(runs) - len(live)
        # Runs we could not page to are counted as live: err towards closed.
        return live, max(total - ghosts, len(live)), ghosts

    waiting, queued, ghosts = split("queued")
    _, in_progress, _ = split("in_progress")

    oldest = max((r.age_seconds for r in waiting), default=0.0)
    ours = {r.branch for r in waiting if r.branch.startswith(limits.branch_prefix)}

    idle = in_progress <= limits.idle_in_progress
    piling = queued >= limits.long_queue or (
        queued > 0 and oldest >= limits.stall_minutes * 60
    )
    backpressure = idle and piling
    is_open = queued < limits.max_queued and not backpressure

    return Verdict(
        ghosts_gt24h=ghosts,
        queued=queued,
        in_progress=in_progress,
        oldest_queued_age_min=int(max(oldest, 0) // 60),
        our_branches_queued=len(ours),
        backpressure=backpressure,
        gate="open" if is_open else "closed",
    )


def _arguments(argv: Sequence[str]) -> argparse.Namespace:
    defaults = Limits()
    parser = argparse.ArgumentParser(description="Read-only CI queue gauge (CI-S21).")
    parser.add_argument("--repo", help="owner/name; default: the origin remote")
    parser.add_argument("--json", action="store_true", help="print JSON")
    parser.add_argument("--max-queued", type=int, default=defaults.max_queued)
    parser.add_argument(
        "--idle-in-progress", type=int, default=defaults.idle_in_progress
    )
    parser.add_argument("--long-queue", type=int, default=defaults.long_queue)
    parser.add_argument("--stall-minutes", type=int, default=defaults.stall_minutes)
    parser.add_argument("--branch-prefix", default=defaults.branch_prefix)
    return parser.parse_args(argv)


def main(
    argv: Sequence[str],
    *,
    api: Api,
    clock: Clock,
    remote_url: Callable[[], str],
    out: Line,
) -> int:
    """Print the verdict and return the exit status. Never raises for CI trouble."""
    args = _arguments(argv)
    limits = Limits(
        args.max_queued,
        args.idle_in_progress,
        args.long_queue,
        args.stall_minutes,
        args.branch_prefix,
    )
    try:
        repository = args.repo or parse_repository(remote_url())
        if not _REPOSITORY.fullmatch(repository):
            raise GateError("--repo must be owner/name")
        verdict = evaluate(api, clock, repository, limits)
    except GateError as error:
        failure = {"gate": "closed", "backpressure": None, "error": str(error)}
        out(json.dumps(failure) if args.json else f"GATE=closed error={error}")
        return UNKNOWN
    out(json.dumps(asdict(verdict)) if args.json else verdict.line())
    return OPEN if verdict.gate == "open" else CLOSED


# The host adapters. `run` is `subprocess.run`, handed in by the entry block, so
# these too can be tested with a fake.


def command_output(run: Callable, argv: list[str]) -> str:
    """Run a fixed argument list (no shell) and return its standard output."""
    try:
        done = run(argv, capture_output=True, text=True, check=True, timeout=60)
    except Exception as error:
        # Only the program name and the error type: stderr may quote a URL.
        raise GateError(f"{argv[0]} failed: {type(error).__name__}") from error
    return done.stdout


def gh_api(run: Callable) -> Api:
    """An `api` that GETs through the GitHub CLI."""

    def get(path: str) -> object:
        text = command_output(run, ["gh", "api", "--method", "GET", path])
        try:
            return json.loads(text)
        except ValueError as error:
            raise GateError("gh api returned something that is not JSON") from error

    return get


def origin_url(run: Callable) -> Callable[[], str]:
    return lambda: command_output(run, ["git", "remote", "get-url", "origin"])


if __name__ == "__main__":
    import subprocess
    import sys
    import time

    sys.exit(
        main(
            sys.argv[1:],
            api=gh_api(subprocess.run),
            clock=time.time,
            remote_url=origin_url(subprocess.run),
            out=print,
        )
    )
